// SPDX-License-Identifier: Apache-2.0

use crate::ast::ExprId;
use crate::intern::Sym;
use crate::rt::RtOp;
use crate::span::{Diagnostic, Span};

use super::checker_core::FnChecker;
use super::scope_types::{CallKind, ReceiverBorrow};
use super::types::{FuncId, Ty, TypeId};

impl<'a> FnChecker<'a> {
    pub(super) fn check_free_call(
        &mut self,
        eid: ExprId,
        sp: Span,
        callee: Sym,
        callee_span: Span,
        args: &[ExprId],
    ) -> TypeId {
        let kw = &self.interner.kw;
        if callee == kw.fn_print || callee == kw.fn_println {
            return self.check_print_call(eid, callee, callee_span, args);
        }
        if callee == kw.fn_assert_eq {
            return self.check_assert_eq_call(eid, sp, callee_span, args);
        }
        if callee == kw.fn_to_str {
            return self.check_to_str_call(eid, callee_span, args);
        }
        if callee == kw.fn_spawn {
            return self.check_spawn_expr(eid, sp, args);
        }
        if let Some(fid) = self.env.lookup_func_in_mod(self.cur_mod, callee) {
            return self.check_user_or_extern_c_call(eid, callee, callee_span, args, fid);
        }
        if let Some(lid) = self.lookup_with_captures(callee) {
            return self.check_closure_var_call(eid, callee_span, lid, args);
        }
        for &arg_e in args { self.check_expr(arg_e, None); }
        self.diags.push(Diagnostic::error("E0425", callee_span, format!("cannot find function `{}` in this scope", self.interner.resolve(callee))));
        TypeId::ERROR
    }

    fn check_closure_var_call(&mut self, eid: ExprId, sp: Span, lid: super::types::LocalId, args: &[ExprId]) -> TypeId {
        let lty = self.out.locals[lid.0 as usize].ty;
        let sig = match self.env.ty(lty) {
            Ty::Fn { params, ret } => Some((params.clone(), *ret)),
            Ty::ClosureAny => super::closure_types::with_active_ctx(|ctx| ctx.table.local_sigs.get(&lid).cloned()).flatten(),
            _ => None,
        };
        let Some((params, ret)) = sig else {
            for &a in args { self.check_expr(a, None); }
            self.diags.push(Diagnostic::error("E0618", sp, format!("expected function, found `{}`", self.env.format_ty(lty, self.interner))));
            return TypeId::ERROR;
        };
        self.check_args_exact(sp, "closure", args, &params);
        self.out.meta_mut(eid).call = Some(CallKind::ClosureCall { local_id: lid });
        ret
    }

    fn check_print_call(&mut self, eid: ExprId, callee: Sym, callee_span: Span, args: &[ExprId]) -> TypeId {
        let newline = callee == self.interner.kw.fn_println;
        if args.len() != 1 {
            self.diags.push(Diagnostic::error("E0061", callee_span, format!("`{}` expects 1 argument, found {}", self.interner.resolve(callee), args.len())));
        } else {
            let aty = self.check_expr(args[0], None);
            if aty == TypeId::SECRET_STR {
                let arg_sp = self.ast.expr_span(args[0]);
                self.diags.push(
                    Diagnostic::error("O503", arg_sp, "Argon DLP Guard: `Secret<str>` cannot be printed, stringified, or serialized to JSON")
                        .with_suggested_fix("redact secret value", "\"[REDACTED]\"".to_string(), arg_sp),
                );
            } else if aty == TypeId::F64 {
                self.out.uses_rt = true;
            } else if !matches!(self.env.ty(aty), Ty::I64 | Ty::Bool | Ty::Str | Ty::Error | Ty::Never) {
                self.diags.push(Diagnostic::error("E0277", self.ast.expr_span(args[0]), format!("`{}` cannot format `{}` (supported: i64, f64, bool, str)", self.interner.resolve(callee), self.env.format_ty(aty, self.interner))));
            }
        }
        self.out.meta_mut(eid).call = Some(CallKind::Print { newline });
        TypeId::UNIT
    }

    fn check_assert_eq_call(&mut self, eid: ExprId, sp: Span, callee_span: Span, args: &[ExprId]) -> TypeId {
        if args.len() != 2 {
            self.diags.push(Diagnostic::error("E0061", callee_span, format!("`assert_eq` expects 2 arguments, found {}", args.len())));
        } else {
            let t0 = self.check_expr(args[0], None);
            let t1 = self.check_expr(args[1], Some(t0));
            if t0 == TypeId::STR { self.out.uses_rt = true; }
            if !self.unify(t0, t1) {
                self.type_mismatch(self.ast.expr_span(args[1]), t0, t1);
            } else if !matches!(
                self.env.ty(t0),
                Ty::I8 | Ty::U8 | Ty::I32 | Ty::U32 | Ty::I64 | Ty::F32 | Ty::F64 | Ty::Bool | Ty::Str | Ty::Error
            ) {
                self.diags.push(Diagnostic::error("E0277", sp, "`assert_eq` supports numeric types, `bool`, and `str`"));
            }
        }
        self.out.meta_mut(eid).call = Some(CallKind::AssertEq);
        TypeId::UNIT
    }

    fn check_to_str_call(&mut self, eid: ExprId, callee_span: Span, args: &[ExprId]) -> TypeId {
        self.out.uses_rt = true;
        if args.len() != 1 {
            self.diags.push(Diagnostic::error("E0061", callee_span, "`to_str` expects 1 argument"));
            return TypeId::STR;
        }
        let aty = self.check_expr(args[0], None);
        if aty == TypeId::SECRET_STR {
            let arg_sp = self.ast.expr_span(args[0]);
            self.diags.push(
                Diagnostic::error("O503", arg_sp, "Argon DLP Guard: `Secret<str>` cannot be printed, stringified, or serialized to JSON")
                    .with_suggested_fix("redact secret value", "\"[REDACTED]\"".to_string(), arg_sp),
            );
        }
        let op = match *self.env.ty(aty) {
            Ty::I64 => RtOp::IntToStr,
            Ty::F64 => RtOp::FloatToStr,
            Ty::Bool => RtOp::BoolToStr,
            _ => {
                self.diags.push(Diagnostic::error("E0277", self.ast.expr_span(args[0]), format!("`to_str` supports `i64`, `f64`, and `bool`, found `{}`", self.env.format_ty(aty, self.interner))));
                RtOp::IntToStr
            }
        };
        self.out.meta_mut(eid).call = Some(CallKind::Rt { op, extra_const0: None, recv_mode: ReceiverBorrow::None });
        TypeId::STR
    }

    fn check_user_or_extern_c_call(&mut self, eid: ExprId, callee: Sym, callee_span: Span, args: &[ExprId], fid: FuncId) -> TypeId {
        let sig = &self.env.funcs[fid.0 as usize];
        let exp: Vec<TypeId> = sig.params.iter().map(|p| p.1).collect();
        self.check_args_exact(callee_span, self.interner.resolve(callee), args, &exp);
        if sig.is_extern_c {
            self.out.uses_rt = true;
            for &(pname, pty, _) in &sig.params {
                if pty != TypeId::I64 && pty != TypeId::F64 && pty != TypeId::BOOL && pty != TypeId::UNIT {
                    self.diags.push(Diagnostic::error("E0308", callee_span, format!("extern \"C\" parameter `{}` must be i64, f64, bool, or ()", self.interner.resolve(pname))));
                }
            }
            if sig.ret_ty != TypeId::I64 && sig.ret_ty != TypeId::F64 && sig.ret_ty != TypeId::BOOL && sig.ret_ty != TypeId::UNIT {
                self.diags.push(Diagnostic::error("E0308", callee_span, "extern \"C\" return type must be i64, f64, bool, or ()"));
            }
            self.out.meta_mut(eid).call = Some(CallKind::ExternC { sym_name: sig.name });
        } else {
            self.out.meta_mut(eid).call = Some(CallKind::User(fid));
        }
        sig.ret_ty
    }
}
