// SPDX-License-Identifier: Apache-2.0

use crate::ast::{BinOp, Block, ExprId, Span, UnOp};
use crate::span::Diagnostic;

use super::checker_core::FnChecker;
use super::types::{Ty, TypeId};

impl<'a> FnChecker<'a> {
    pub(super) fn check_borrow_expr(&mut self, eid: ExprId, sp: Span, mutable: bool, expr: ExprId) -> TypeId {
        let _ = eid;
        let inner_ty = self.check_expr(expr, None);
        if inner_ty == TypeId::ERROR {
            TypeId::ERROR
        } else if !self.is_valid_lvalue(expr) {
            self.diags.push(Diagnostic::error("E0515", sp, "cannot take reference to a temporary value (bind it with `let` first)"));
            TypeId::ERROR
        } else if let Some(rty) = self.env.get_ref(inner_ty, mutable) {
            rty
        } else {
            self.diags.push(Diagnostic::error("E0413", sp, "reference nesting depth exceeds limit"));
            TypeId::ERROR
        }
    }

    pub(super) fn check_unary_expr(&mut self, sp: Span, op: UnOp, expr: ExprId) -> TypeId {
        let inner = self.check_expr(expr, None);
        match op {
            UnOp::Neg => {
                if inner.is_signed_int() || inner.is_float() {
                    inner
                } else {
                    if !self.unify(TypeId::I64, inner) { self.type_mismatch(sp, TypeId::I64, inner); }
                    TypeId::I64
                }
            }
            UnOp::Not => {
                if !self.unify(TypeId::BOOL, inner) { self.type_mismatch(sp, TypeId::BOOL, inner); }
                TypeId::BOOL
            }
            UnOp::Deref => match *self.env.ty(inner) {
                Ty::Ref { inner: deref_ty, .. } => deref_ty,
                Ty::Error => TypeId::ERROR,
                _ => {
                    self.diags.push(Diagnostic::error("E0614", sp, format!("type `{}` cannot be dereferenced", self.env.format_ty(inner, self.interner))));
                    TypeId::ERROR
                }
            },
        }
    }

    pub(super) fn check_binary_expr(&mut self, sp: Span, op: BinOp, lhs: ExprId, rhs: ExprId) -> TypeId {
        let lty = self.check_expr(lhs, None);
        let rty = self.check_expr(rhs, Some(lty));
        match op {
            BinOp::Add if lty == TypeId::STR || rty == TypeId::STR => {
                self.out.uses_rt = true;
                if !self.unify(TypeId::STR, lty) { self.type_mismatch(self.ast.expr_span(lhs), TypeId::STR, lty); }
                if !self.unify(TypeId::STR, rty) { self.type_mismatch(self.ast.expr_span(rhs), TypeId::STR, rty); }
                TypeId::STR
            }
            BinOp::Rem | BinOp::BitAnd | BinOp::BitOr | BinOp::BitXor | BinOp::Shl | BinOp::Shr
                if lty.is_float() || rty.is_float() =>
            {
                self.diags.push(Diagnostic::error("E0369", sp, "integer binary operator cannot be applied to float"));
                TypeId::ERROR
            }
            BinOp::Add | BinOp::Sub | BinOp::Mul | BinOp::Div => {
                let ty = if lty.is_numeric() { lty } else if rty.is_numeric() { rty } else { TypeId::I64 };
                if !self.unify(ty, lty) { self.type_mismatch(self.ast.expr_span(lhs), ty, lty); }
                if !self.unify(ty, rty) { self.type_mismatch(self.ast.expr_span(rhs), ty, rty); }
                ty
            }
            BinOp::Rem | BinOp::BitAnd | BinOp::BitOr | BinOp::BitXor | BinOp::Shl | BinOp::Shr => {
                let ty = if lty.is_int() { lty } else if rty.is_int() { rty } else { TypeId::I64 };
                if !self.unify(ty, lty) { self.type_mismatch(self.ast.expr_span(lhs), ty, lty); }
                if !self.unify(ty, rty) { self.type_mismatch(self.ast.expr_span(rhs), ty, rty); }
                ty
            }
            BinOp::Lt | BinOp::Le | BinOp::Gt | BinOp::Ge => {
                let ty = if lty.is_numeric() { lty } else if rty.is_numeric() { rty } else { TypeId::I64 };
                if !self.unify(ty, lty) { self.type_mismatch(self.ast.expr_span(lhs), ty, lty); }
                if !self.unify(ty, rty) { self.type_mismatch(self.ast.expr_span(rhs), ty, rty); }
                TypeId::BOOL
            }
            BinOp::And | BinOp::Or => {
                if !self.unify(TypeId::BOOL, lty) { self.type_mismatch(self.ast.expr_span(lhs), TypeId::BOOL, lty); }
                if !self.unify(TypeId::BOOL, rty) { self.type_mismatch(self.ast.expr_span(rhs), TypeId::BOOL, rty); }
                TypeId::BOOL
            }
            BinOp::Eq | BinOp::Ne => self.check_eq_op(sp, lhs, rhs, lty, rty),
        }
    }

    fn check_eq_op(&mut self, sp: Span, _lhs: ExprId, rhs: ExprId, lty: TypeId, rty: TypeId) -> TypeId {
        if lty == TypeId::STR { self.out.uses_rt = true; }
        if !self.unify(lty, rty) {
            self.type_mismatch(self.ast.expr_span(rhs), lty, rty);
        } else if !matches!(
            self.env.ty(lty),
            Ty::I8 | Ty::U8 | Ty::I32 | Ty::U32 | Ty::I64 | Ty::F32 | Ty::F64 | Ty::Bool | Ty::Str | Ty::Error | Ty::Never
        ) {
            self.diags.push(Diagnostic::error("E0369", sp, format!("binary equality cannot be applied directly to `{}`", self.env.format_ty(lty, self.interner))));
        }
        TypeId::BOOL
    }

    pub(super) fn check_if_expr(&mut self, cond: ExprId, then_blk: &Block, else_expr: Option<ExprId>, hint: Option<TypeId>) -> TypeId {
        let cty = self.check_expr(cond, Some(TypeId::BOOL));
        if !self.unify(TypeId::BOOL, cty) { self.type_mismatch(self.ast.expr_span(cond), TypeId::BOOL, cty); }
        let branch_hint = if else_expr.is_some() { hint } else { None };
        let then_ty = self.check_block_hint(then_blk, branch_hint);
        if let Some(el) = else_expr {
            let else_ty = self.check_expr(el, Some(then_ty));
            if let Some(joined) = self.join_types(then_ty, else_ty) {
                joined
            } else {
                self.type_mismatch(self.ast.expr_span(el), then_ty, else_ty);
                TypeId::ERROR
            }
        } else {
            if !self.unify(TypeId::UNIT, then_ty) { self.type_mismatch(then_blk.span, TypeId::UNIT, then_ty); }
            TypeId::UNIT
        }
    }
}
