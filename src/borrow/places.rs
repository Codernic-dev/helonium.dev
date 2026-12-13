// SPDX-License-Identifier: Apache-2.0

use crate::ast::{Expr, ExprId, UnOp};
use crate::sema::Ty;

use super::state::{BorrowChecker, PlaceBase};

impl<'a> BorrowChecker<'a> {
    pub(super) fn analyze_place(&self, eid: ExprId) -> PlaceBase {
        match self.ctx.ast.expr(eid) {
            Expr::Var(_) => {
                if let Some(lid) = self.ctx.checked.meta(eid).local {
                    PlaceBase::DirectLocal(lid)
                } else {
                    PlaceBase::Other
                }
            }
            Expr::Unary {
                op: UnOp::Deref,
                expr,
            } => self.analyze_deref_place(*expr),
            Expr::Field { base, .. } => self.analyze_field_like_place(eid, *base),
            Expr::MethodCall { receiver, .. }
                if self.ctx.checked.meta(eid).field.is_some() =>
            {
                self.analyze_field_like_place(eid, *receiver)
            }
            _ => PlaceBase::Other,
        }
    }

    fn analyze_deref_place(&self, expr: ExprId) -> PlaceBase {
        let ptr_ty = self.ctx.checked.meta(expr).ty;
        let is_mut_ref = matches!(
            self.ctx.env.ty(ptr_ty),
            Ty::Ref { mutable: true, .. }
        );
        match self.analyze_place(expr) {
            PlaceBase::DirectLocal(lid) => PlaceBase::ThroughRef {
                root_ref: lid,
                all_mut_refs: is_mut_ref,
            },
            PlaceBase::ThroughRef {
                root_ref,
                all_mut_refs,
            } => PlaceBase::ThroughRef {
                root_ref,
                all_mut_refs: all_mut_refs && is_mut_ref,
            },
            PlaceBase::Other => PlaceBase::Other,
        }
    }

    pub(super) fn analyze_field_like_place(&self, eid: ExprId, base: ExprId) -> PlaceBase {
        let deref_cnt = self
            .ctx
            .checked
            .meta(eid)
            .field
            .map(|f| f.deref_count)
            .unwrap_or(0);
        if deref_cnt == 0 {
            self.analyze_place(base)
        } else {
            let all_mut = self.resolve_field_deref_mutability(base, deref_cnt as u32);
            match self.analyze_place(base) {
                PlaceBase::DirectLocal(lid) => PlaceBase::ThroughRef {
                    root_ref: lid,
                    all_mut_refs: all_mut,
                },
                PlaceBase::ThroughRef {
                    root_ref,
                    all_mut_refs,
                } => PlaceBase::ThroughRef {
                    root_ref,
                    all_mut_refs: all_mut_refs && all_mut,
                },
                PlaceBase::Other => PlaceBase::Other,
            }
        }
    }

    fn resolve_field_deref_mutability(&self, base: ExprId, deref_cnt: u32) -> bool {
        let mut cur_ty = self.ctx.checked.meta(base).ty;
        let mut all_mut = true;
        for _ in 0..deref_cnt {
            if let Ty::Ref { mutable, inner } = *self.ctx.env.ty(cur_ty) {
                all_mut = all_mut && mutable;
                cur_ty = inner;
            }
        }
        all_mut
    }
}
