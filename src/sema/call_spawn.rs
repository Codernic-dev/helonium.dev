// SPDX-License-Identifier: Apache-2.0

use crate::ast::{Expr, ExprId};
use crate::span::{Diagnostic, Span};

use super::checker_core::FnChecker;
use super::scope_types::CallKind;
use super::types::{FuncId, Ty, TypeId};

impl<'a> FnChecker<'a> {
    pub(super) fn check_spawn_expr(&mut self, eid: ExprId, sp: Span, outer_args: &[ExprId]) -> TypeId {
        self.out.uses_rt = true;
        if outer_args.len() != 1 {
            self.diags.push(Diagnostic::error("E0061", sp, "`spawn(...)` expects a single function call expression, e.g. `spawn(worker(a, b))`"));
            return TypeId::ERROR;
        }
        let inner_call = outer_args[0];
        if matches!(self.ast.expr(inner_call), Expr::Closure { .. } | Expr::Var(_)) {
            return self.check_spawn_closure(eid, sp, inner_call);
        }
        let Some((fid, callee_sym, callee_sp, inner_args)) = self.resolve_spawn_target(inner_call) else {
            return TypeId::ERROR;
        };
        let sig = &self.env.funcs[fid.0 as usize];
        let exp: Vec<TypeId> = sig.params.iter().map(|p| p.1).collect();
        self.check_args_exact(callee_sp, self.interner.resolve(callee_sym), &inner_args, &exp);
        self.validate_spawn_thread_safety(sp, &inner_args, fid);

        self.out.meta_mut(inner_call).ty = sig.ret_ty;
        self.out.meta_mut(inner_call).call = Some(CallKind::User(fid));
        self.out.meta_mut(eid).call = Some(CallKind::SpawnTask { target_fn: fid });

        self.env.task_ty_for(sig.ret_ty).unwrap_or_else(|| {
            self.diags.push(Diagnostic::error(
                "E0277",
                sp,
                format!("spawned function return type `{}` is not supported in `Task<T>` (use `i64`, `f64`, `bool`, `str`, or `()`)", self.env.format_ty(sig.ret_ty, self.interner)),
            ));
            TypeId::ERROR
        })
    }

    fn resolve_spawn_target(&mut self, inner_call: ExprId) -> Option<(FuncId, crate::intern::Sym, Span, Vec<ExprId>)> {
        match self.ast.expr(inner_call) {
            Expr::Call { callee, callee_span, args, .. } => {
                let Some(fid) = self.env.lookup_func_in_mod(self.cur_mod, *callee) else {
                    self.diags.push(Diagnostic::error("E0425", *callee_span, format!("cannot find function `{}` to spawn", self.interner.resolve(*callee))));
                    return None;
                };
                Some((fid, *callee, *callee_span, args.clone()))
            }
            Expr::PathCall { ns, member, member_span, has_parens: true, args, .. } => {
                self.resolve_spawn_path_call(*ns, *member, *member_span, args.clone())
            }
            _ => {
                self.diags.push(Diagnostic::error("E0277", self.ast.expr_span(inner_call), "`spawn(...)` requires a direct function call `spawn(my_fn(args...))`"));
                None
            }
        }
    }

    fn resolve_spawn_path_call(&mut self, ns: crate::intern::Sym, member: crate::intern::Sym, member_span: Span, args: Vec<ExprId>) -> Option<(FuncId, crate::intern::Sym, Span, Vec<ExprId>)> {
        if let Some(&target_mod) = self.env.mod_scopes[self.cur_mod.0 as usize].submods.get(&ns) {
            if let Some(&(fid, is_pub, orig_mod)) = self.env.mod_scopes[target_mod.0 as usize].funcs.get(&member) {
                if !is_pub && orig_mod != self.cur_mod && target_mod != self.cur_mod {
                    self.diags.push(Diagnostic::error("E0603", member_span, format!("function `{}::{}` is private", self.interner.resolve(ns), self.interner.resolve(member))));
                }
                Some((fid, member, member_span, args))
            } else {
                self.diags.push(Diagnostic::error("E0425", member_span, format!("cannot find function `{}::{}` to spawn", self.interner.resolve(ns), self.interner.resolve(member))));
                None
            }
        } else {
            self.diags.push(Diagnostic::error("E0277", member_span, "`spawn(...)` requires a direct function call `spawn(my_fn(args...))`"));
            None
        }
    }

    fn check_spawn_closure(&mut self, eid: ExprId, sp: Span, closure_e: ExprId) -> TypeId {
        let cty = if matches!(self.ast.expr(closure_e), Expr::Closure { .. }) {
            let hint = super::closure::ClosureHint { params: Some(&[]), ret: None };
            let t = self.check_closure_expr(closure_e, self.ast.expr_span(closure_e), hint, None);
            self.out.meta_mut(closure_e).ty = t;
            t
        } else {
            self.check_expr(closure_e, None)
        };
        let ret_ty = if let Some(cid) = self.out.meta(closure_e).closure_id {
            self.validate_closure_send(cid, sp);
            super::closure_types::with_active_ctx(|ctx| ctx.table.defs.get(cid as usize).map(|d| d.ret_ty)).flatten().unwrap_or(TypeId::UNIT)
        } else if let Ty::Fn { params, ret } = self.env.ty(cty) {
            if !params.is_empty() {
                self.diags.push(Diagnostic::error("E0057", sp, "`spawn(closure)` expects a 0-argument closure `|| ...`"));
            }
            *ret
        } else if let Some(lid) = self.out.meta(closure_e).local {
            super::closure_types::with_active_ctx(|ctx| ctx.table.local_sigs.get(&lid).map(|s| s.1)).flatten().unwrap_or(TypeId::UNIT)
        } else {
            self.diags.push(Diagnostic::error("E0277", sp, "`spawn(...)` expects a function call or 0-arg closure"));
            return TypeId::ERROR;
        };
        self.out.meta_mut(eid).call = Some(CallKind::SpawnClosure);
        self.env.task_ty_for(ret_ty).unwrap_or(TypeId::ERROR)
    }

    fn validate_spawn_thread_safety(&mut self, sp: Span, inner_args: &[ExprId], fid: FuncId) {
        let sig = &self.env.funcs[fid.0 as usize];
        for (i, &(_, pty, _)) in sig.params.iter().enumerate() {
            if !self.env.is_send(pty) {
                let err_sp = inner_args.get(i).map(|&e| self.ast.expr_span(e)).unwrap_or(sp);
                self.diags.push(
                    Diagnostic::error("E0597", err_sp,
                        format!("cannot pass `{}` into `spawn(...)`: spawned tasks require `'static + Send` owned values (no stack `&` references)", self.env.format_ty(pty, self.interner)))
                    .with_help("pass owned values (`Shared<T>`, `Mutex<T>`, `RwLock<T>`, `Channel<T>`, structs, `str`, scalars) instead of stack borrows"),
                );
            }
        }
    }
}
