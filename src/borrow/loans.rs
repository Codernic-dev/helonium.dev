// SPDX-License-Identifier: Apache-2.0

use crate::ast::ExprId;
use crate::sema::LocalId;
use crate::span::{Diagnostic, Span};

use super::state::{BorrowChecker, Loan, MoveState, PlaceBase};

impl<'a> BorrowChecker<'a> {
    pub(super) fn create_borrow(
        &mut self,
        target_expr: ExprId,
        mutable: bool,
        sp: Span,
        hold_until: u32,
    ) {
        match self.analyze_place(target_expr) {
            PlaceBase::DirectLocal(lid) => {
                self.create_direct_borrow(lid, mutable, sp, hold_until);
            }
            PlaceBase::ThroughRef {
                root_ref,
                all_mut_refs,
            } => {
                self.create_through_ref_borrow(root_ref, all_mut_refs, mutable, sp, hold_until);
            }
            PlaceBase::Other => {}
        }
    }

    fn create_direct_borrow(
        &mut self,
        lid: LocalId,
        mutable: bool,
        sp: Span,
        hold_until: u32,
    ) {
        if let MoveState::Moved(mv_sp) = self.states[lid.0 as usize] {
            self.diags.push(
                Diagnostic::error(
                    "E0382",
                    sp,
                    format!("borrow of moved value `{}`", self.local_name(lid)),
                )
                .with_secondary(mv_sp, "value moved here"),
            );
            return;
        }
        if !self.validate_direct_borrow_mutability(lid, mutable, sp) {
            return;
        }
        let conflicts = if mutable {
            self.validate_mutable_borrow_conflicts(lid, sp)
        } else {
            self.validate_shared_borrow_conflicts(lid, sp)
        };
        if conflicts {
            return;
        }
        self.loans.push(Loan {
            target: lid,
            mutable,
            span: sp,
            expires_at: hold_until,
        });
    }


    fn create_through_ref_borrow(
        &mut self, root_ref: LocalId, all_mut_refs: bool, mutable: bool, sp: Span, hold_until: u32,
    ) {
        if let MoveState::Moved(mv_sp) = self.states[root_ref.0 as usize] {
            self.diags.push(
                Diagnostic::error(
                    "E0382",
                    sp,
                    format!(
                        "reborrow of moved reference `{}`",
                        self.local_name(root_ref)
                    ),
                )
                .with_secondary(mv_sp, "reference moved here"),
            );
            return;
        }
        if mutable && !all_mut_refs {
            self.diags.push(Diagnostic::error(
                "E0596",
                sp,
                format!(
                    "cannot borrow data in `&` reference `{}` as mutable",
                    self.local_name(root_ref)
                ),
            ));
            return;
        }
        let conflicts = if mutable { self.validate_mutable_borrow_conflicts(root_ref, sp) } else { self.validate_shared_borrow_conflicts(root_ref, sp) };
        if conflicts { return; }
        self.loans.push(Loan { target: root_ref, mutable, span: sp, expires_at: hold_until });
    }
}
