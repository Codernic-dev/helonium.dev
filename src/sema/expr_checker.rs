// SPDX-License-Identifier: Apache-2.0

use crate::ast::{Expr, ExprId};
use super::checker_core::FnChecker;
use super::types::{PortId, StructId, Ty, TypeId};

impl<'a> FnChecker<'a> {
    pub(super) fn check_expr(&mut self, eid: ExprId, expected_hint: Option<TypeId>) -> TypeId {
        let sp = self.ast.expr_span(eid);
        let mut ty = match self.ast.expr(eid) {
            Expr::Int(_) => match expected_hint {
                Some(h) if h.is_int() => h,
                _ => TypeId::I64,
            },
            Expr::Float(_) => if expected_hint == Some(TypeId::F32) { TypeId::F32 } else { TypeId::F64 },
            Expr::Bool(_) => TypeId::BOOL,
            Expr::Str(_) => TypeId::STR,
            Expr::Unit => TypeId::UNIT,
            Expr::Var(sym) => self.check_var_expr(eid, sp, *sym),
            Expr::Field { base, field } => self.check_field_expr(eid, sp, *base, *field),
            Expr::StructInit { name, fields, .. } => self.check_struct_init_expr(eid, sp, *name, fields),
            Expr::Borrow { mutable, expr } => self.check_borrow_expr(eid, sp, *mutable, *expr),
            Expr::Unary { op, expr } => self.check_unary_expr(sp, *op, *expr),
            Expr::Binary { op, lhs, rhs } => self.check_binary_expr(sp, *op, *lhs, *rhs),
            Expr::Call { callee, callee_span, args, .. } => self.check_free_call(eid, sp, *callee, *callee_span, args),
            Expr::PathCall { ns, type_arg, type_arg2, member, member_span, has_parens, args, .. } => {
                self.check_path_call(eid, sp, *ns, *type_arg, *type_arg2, *member, *member_span, *has_parens, args, expected_hint)
            }
            Expr::MethodCall { receiver, method, method_span, args } => {
                self.check_method_call(eid, sp, *receiver, *method, *method_span, args)
            }
            Expr::Block(blk) => self.check_block_hint(blk, expected_hint),
            Expr::If { cond, then_blk, else_expr } => self.check_if_expr(*cond, then_blk, *else_expr, expected_hint),
            Expr::Match { scrutinee, arms } => self.check_match(eid, sp, *scrutinee, arms),
            Expr::Try(inner) => self.check_try_expr(eid, sp, *inner),
            Expr::Closure { .. } => self.check_closure_expr(eid, sp, Default::default(), expected_hint),
            Expr::Hole => return self.check_typed_hole_expr(eid, sp, expected_hint),
        };

        if let Some(exp_ty) = expected_hint {
            ty = self.apply_expected_hint_coercion(eid, sp, ty, exp_ty);
        }
        self.out.meta_mut(eid).ty = ty;
        ty
    }

    fn apply_expected_hint_coercion(
        &mut self,
        eid: ExprId,
        sp: crate::span::Span,
        mut ty: TypeId,
        exp_ty: TypeId,
    ) -> TypeId {
        if exp_ty == ty || ty == TypeId::ERROR || exp_ty == TypeId::ERROR {
            return ty;
        }
        match *self.env.ty(exp_ty) {
            Ty::DynPort { port_id, mutable: need_mut } => {
                ty = self.coerce_to_dyn_port(eid, sp, ty, exp_ty, port_id, need_mut);
            }
            Ty::Ref { mutable: false, inner: exp_inner } => {
                if let Ty::Ref { mutable: true, inner: got_inner } = *self.env.ty(ty) {
                    if exp_inner == got_inner { ty = exp_ty; }
                }
            }
            Ty::Slice { elem: exp_el, mutable: false } => {
                if let Ty::Slice { elem: got_el, mutable: true } = *self.env.ty(ty) {
                    if exp_el == got_el { ty = exp_ty; }
                }
            }
            _ => {}
        }
        ty
    }

    fn coerce_to_dyn_port(
        &mut self,
        eid: ExprId,
        sp: crate::span::Span,
        ty: TypeId,
        exp_ty: TypeId,
        port_id: PortId,
        need_mut: bool,
    ) -> TypeId {
        match *self.env.ty(ty) {
            Ty::Ref { mutable: got_mut, inner } => {
                if let Ty::Struct(sid) = *self.env.ty(inner) {
                    return self.coerce_struct_to_dyn_port(eid, sp, ty, exp_ty, port_id, sid, need_mut, got_mut);
                }
            }
            Ty::DynPort { port_id: got_pid, mutable: true } if got_pid == port_id && !need_mut => {
                return exp_ty;
            }
            _ => {}
        }
        ty
    }

    #[allow(clippy::too_many_arguments)]
    fn coerce_struct_to_dyn_port(
        &mut self,
        eid: ExprId,
        sp: crate::span::Span,
        ty: TypeId,
        exp_ty: TypeId,
        port_id: PortId,
        sid: StructId,
        need_mut: bool,
        got_mut: bool,
    ) -> TypeId {
        if need_mut && !got_mut {
            let msg = format!("cannot coerce immutable `{}` into `{}`", self.env.format_ty(ty, self.interner), self.env.format_ty(exp_ty, self.interner));
            self.diags.push(crate::span::Diagnostic::error("E0596", sp, msg).with_help("borrow the adapter mutably with `&mut`"));
            return TypeId::ERROR;
        }
        if let Some(tag) = self.env.find_port_impl(port_id, sid) {
            self.out.meta_mut(eid).port_coerce = Some((port_id, tag));
            return exp_ty;
        }
        let pname = self.interner.resolve(self.env.ports[port_id.0 as usize].name);
        let sname = self.interner.resolve(self.env.structs[sid.0 as usize].name);
        self.diags.push(
            crate::span::Diagnostic::error("E0277", sp, format!("the port `{}` is not implemented for `{}`", pname, sname))
                .with_help(format!("implement `impl {} for {} {{ ... }}`", pname, sname)),
        );
        TypeId::ERROR
    }

    fn check_try_expr(&mut self, eid: ExprId, sp: crate::span::Span, inner: ExprId) -> TypeId {
        let in_ty = self.check_expr(inner, None);
        if in_ty == TypeId::ERROR { return TypeId::ERROR; }
        match *self.env.ty(in_ty) {
            Ty::Option(t) => {
                if !matches!(self.env.ty(self.ret_ty), Ty::Option(_)) {
                    self.diags.push(crate::span::Diagnostic::error("E0277", sp, format!("the `?` operator can only be used in a function that returns `Option`, found `{}`", self.env.format_ty(self.ret_ty, self.interner))));
                    return TypeId::ERROR;
                }
                self.out.meta_mut(eid).ty = t;
                t
            }
            Ty::Result { ok, err } => {
                if let Ty::Result { err: fn_err, .. } = *self.env.ty(self.ret_ty) {
                    if err != fn_err {
                        self.diags.push(crate::span::Diagnostic::error("E0277", sp, format!("the `?` operator cannot convert error type `{}` to `{}`", self.env.format_ty(err, self.interner), self.env.format_ty(fn_err, self.interner))));
                        return TypeId::ERROR;
                    }
                    self.out.meta_mut(eid).ty = ok;
                    ok
                } else {
                    self.diags.push(crate::span::Diagnostic::error("E0277", sp, format!("the `?` operator can only be used in a function that returns `Result`, found `{}`", self.env.format_ty(self.ret_ty, self.interner))));
                    TypeId::ERROR
                }
            }
            _ => {
                self.diags.push(crate::span::Diagnostic::error("E0277", sp, format!("the `?` operator can only be applied to `Option` or `Result`, found `{}`", self.env.format_ty(in_ty, self.interner))));
                TypeId::ERROR
            }
        }
    }

    fn check_typed_hole_expr(
        &mut self,
        eid: ExprId,
        sp: crate::span::Span,
        expected_hint: Option<TypeId>,
    ) -> TypeId {
        let ty = expected_hint.unwrap_or(TypeId::ERROR);
        let exp_str = if let Some(t) = expected_hint {
            self.env.format_ty(t, self.interner)
        } else {
            "unknown".to_string()
        };
        let mut in_scope = Vec::new();
        for scope in &self.scopes {
            for &(sym, lid) in scope {
                let lty = self.out.locals[lid.0 as usize].ty;
                in_scope.push((self.interner.resolve(sym).to_string(), self.env.format_ty(lty, self.interner)));
            }
        }
        let uniq = expected_hint.and_then(|_| {
            let mut m = in_scope.iter().filter(|(n, t)| t == &exp_str && n != "result");
            let first = m.next()?.0.clone();
            if m.next().is_none() { Some(first) } else { None }
        });
        super::holes::record_hole(super::holes::HoleReport { span: sp, expected_type: exp_str.clone(), in_scope });
        let mut diag = crate::span::Diagnostic::error(
            "E0901", sp, format!("typed hole `??` requires value of type `{exp_str}`"),
        ).with_expected_found(exp_str, "??");
        if let Some(name) = uniq {
            diag = diag.with_suggested_fix(format!("fill typed hole with `{name}`"), name, sp);
        }
        self.diags.push(diag);
        self.out.meta_mut(eid).ty = ty;
        ty
    }
}
