// SPDX-License-Identifier: Apache-2.0

use crate::ast::ExprId;
use crate::sema::{LocalId, TypeId};
use crate::span::{Diagnostic, Span};

use super::state::{BorrowChecker, MoveState, PlaceBase};

impl<'a> BorrowChecker<'a> {
    pub(super) fn consume_or_copy_local(&mut self, lid: LocalId, sp: Span) {
        if let MoveState::Moved(mv_sp) = self.states[lid.0 as usize] {
            let name = self.local_name(lid).to_string();
            self.diags.push(
                Diagnostic::error(
                    "E0382",
                    sp,
                    format!("use of moved value `{}`", name),
                )
                .with_primary_label("value used here after move")
                .with_secondary(mv_sp, "value moved here")
                .with_suggested_fix(
                    "borrow instead of moving",
                    format!("&{}", name),
                    mv_sp,
                )
                .with_help(
                    "pass a reference (`&`) instead of moving, or annotate the type with `#[derive(Copy)]`",
                ),
            );
            return;
        }

        let ty = self.ctx.checked.locals[lid.0 as usize].ty;
        if self.ctx.env.is_copy(ty) {
            self.check_copy_local_read(lid, sp);
        } else {
            self.check_move_local(lid, sp);
        }
    }

    fn check_copy_local_read(&mut self, lid: LocalId, sp: Span) {
        if let Some(loan) = self
            .loans
            .iter()
            .find(|l| l.target == lid && l.mutable)
            .copied()
        {
            self.diags.push(
                Diagnostic::error(
                    "E0503",
                    sp,
                    format!(
                        "cannot use `{}` because it was mutably borrowed",
                        self.local_name(lid)
                    ),
                )
                .with_secondary(loan.span, "mutable borrow occurs here"),
            );
        }
    }

    fn check_move_local(&mut self, lid: LocalId, sp: Span) {
        if let Some(loan) = self.loans.iter().find(|l| l.target == lid).copied() {
            self.diags.push(
                Diagnostic::error(
                    "E0505",
                    sp,
                    format!(
                        "cannot move out of `{}` because it is borrowed",
                        self.local_name(lid)
                    ),
                )
                .with_secondary(loan.span, "borrow occurs here"),
            );
            return;
        }
        self.states[lid.0 as usize] = MoveState::Moved(sp);
    }

    pub(super) fn check_field_like_expr(&mut self, eid: ExprId, base: ExprId, sp: Span) {
        let cur_step = self.step_of(eid);
        self.expire_loans(cur_step);
        let field_ty = self.ctx.checked.meta(eid).ty;
        match self.analyze_place(eid) {
            PlaceBase::DirectLocal(lid) => {
                self.check_direct_local_field(lid, field_ty, sp);
            }
            PlaceBase::ThroughRef { root_ref, .. } => {
                self.check_through_ref_field(root_ref, field_ty, sp);
            }
            PlaceBase::Other => {
                let bs = self.step_of(base);
                self.check_value_expr(base, bs);
            }
        }
    }

    fn check_direct_local_field(&mut self, lid: LocalId, field_ty: TypeId, sp: Span) {
        if self.check_direct_field_moved(lid, sp) {
            return;
        }
        if self.ctx.env.is_copy(field_ty) {
            self.check_direct_field_copy(lid, sp);
        } else {
            self.check_direct_field_non_copy(lid, sp);
        }
    }

    fn check_direct_field_moved(&mut self, lid: LocalId, sp: Span) -> bool {
        if let MoveState::Moved(mv_sp) = self.states[lid.0 as usize] {
            self.diags.push(
                Diagnostic::error(
                    "E0382",
                    sp,
                    format!("use of moved value `{}`", self.local_name(lid)),
                )
                .with_secondary(mv_sp, "value moved here"),
            );
            true
        } else {
            false
        }
    }

    fn check_direct_field_copy(&mut self, lid: LocalId, sp: Span) {
        if let Some(loan) = self
            .loans
            .iter()
            .find(|l| l.target == lid && l.mutable)
            .copied()
        {
            self.diags.push(
                Diagnostic::error(
                    "E0503",
                    sp,
                    format!(
                        "cannot read `{}` while it is mutably borrowed",
                        self.local_name(lid)
                    ),
                )
                .with_secondary(loan.span, "mutable borrow occurs here"),
            );
        }
    }

    fn check_direct_field_non_copy(&mut self, lid: LocalId, sp: Span) {
        if let Some(loan) = self.loans.iter().find(|l| l.target == lid).copied() {
            self.diags.push(
                Diagnostic::error(
                    "E0505",
                    sp,
                    format!(
                        "cannot move out of `{}` because it is borrowed",
                        self.local_name(lid)
                    ),
                )
                .with_secondary(loan.span, "borrow occurs here"),
            );
        } else {
            self.states[lid.0 as usize] = MoveState::Moved(sp);
        }
    }

    fn check_through_ref_field(&mut self, root_ref: LocalId, field_ty: TypeId, sp: Span) {
        if let MoveState::Moved(mv_sp) = self.states[root_ref.0 as usize] {
            self.diags.push(
                Diagnostic::error(
                    "E0382",
                    sp,
                    format!("use of moved reference `{}`", self.local_name(root_ref)),
                )
                .with_secondary(mv_sp, "reference moved here"),
            );
            return;
        }
        if let Some(loan) = self.loans.iter().find(|l| l.target == root_ref && l.mutable).copied() {
            self.diags.push(
                Diagnostic::error(
                    "E0503",
                    sp,
                    format!("cannot read `{}` while it is mutably borrowed", self.local_name(root_ref)),
                )
                .with_secondary(loan.span, "mutable borrow occurs here"),
            );
            return;
        }
        if !self.ctx.env.is_copy(field_ty) {
            self.diags.push(
                Diagnostic::error(
                    "E0507",
                    sp,
                    "cannot move non-`Copy` field out of a reference",
                )
                .with_help("borrow the field with `&` or implement `#[derive(Copy)]`"),
            );
        }
    }
}
