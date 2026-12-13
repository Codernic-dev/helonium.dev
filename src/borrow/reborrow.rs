// SPDX-License-Identifier: Apache-2.0

use crate::ast::ExprId;
use crate::sema::LocalId;
use crate::span::{Diagnostic, Span};

use super::state::{BorrowChecker, Loan, MoveState, PlaceBase};

impl<'a> BorrowChecker<'a> {
    pub(super) fn check_deref_receiver_reborrow(
        &mut self,
        receiver: ExprId,
        mutable: bool,
        sp: Span,
        hold_until: u32,
    ) {
        let Some(root_ref) = self.find_receiver_root_ref(receiver) else {
            self.check_value_expr(receiver, hold_until);
            return;
        };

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

        if self.validate_reborrow_conflicts(root_ref, mutable, sp) {
            return;
        }

        self.loans.push(Loan {
            target: root_ref,
            mutable,
            span: sp,
            expires_at: hold_until,
        });
    }

    fn find_receiver_root_ref(&self, receiver: ExprId) -> Option<LocalId> {
        match self.analyze_place(receiver) {
            PlaceBase::DirectLocal(lid) => Some(lid),
            PlaceBase::ThroughRef { root_ref, .. } => Some(root_ref),
            PlaceBase::Other => None,
        }
    }

    fn validate_reborrow_conflicts(
        &mut self,
        root_ref: LocalId,
        mutable: bool,
        sp: Span,
    ) -> bool {
        if mutable {
            self.validate_mutable_reborrow(root_ref, sp)
        } else {
            self.validate_shared_reborrow(root_ref, sp)
        }
    }

    fn validate_mutable_reborrow(&mut self, root_ref: LocalId, sp: Span) -> bool {
        let Some(existing) = self.loans.iter().find(|l| l.target == root_ref).copied() else {
            return false;
        };
        let code = if existing.mutable { "E0499" } else { "E0502" };
        self.diags.push(
            Diagnostic::error(
                code,
                sp,
                format!(
                    "cannot mutably reborrow `{}` while it is already borrowed",
                    self.local_name(root_ref)
                ),
            )
            .with_secondary(existing.span, "previous borrow occurs here"),
        );
        true
    }

    fn validate_shared_reborrow(&mut self, root_ref: LocalId, sp: Span) -> bool {
        let Some(existing) = self
            .loans
            .iter()
            .find(|l| l.target == root_ref && l.mutable)
            .copied()
        else {
            return false;
        };
        self.diags.push(
            Diagnostic::error(
                "E0502",
                sp,
                format!(
                    "cannot reborrow `{}` while it is mutably borrowed",
                    self.local_name(root_ref)
                ),
            )
            .with_secondary(existing.span, "mutable borrow occurs here"),
        );
        true
    }
}
