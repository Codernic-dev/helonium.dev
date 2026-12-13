// SPDX-License-Identifier: Apache-2.0

use crate::ast::{AssignOp, Expr, ExprId};
use crate::sema::LocalId;
use crate::span::{Diagnostic, Span};

use super::state::{BorrowChecker, MoveState, PlaceBase};

impl<'a> BorrowChecker<'a> {
    pub(super) fn check_assignment(&mut self, target: ExprId, op: AssignOp) {
        let sp = self.ctx.ast.expr_span(target);
        match self.analyze_place(target) {
            PlaceBase::DirectLocal(lid) => {
                self.check_direct_local_assign(lid, target, op, sp);
            }
            PlaceBase::ThroughRef {
                root_ref,
                all_mut_refs,
            } => {
                self.check_through_ref_assign(root_ref, all_mut_refs, sp);
            }
            PlaceBase::Other => {}
        }
    }

    fn check_direct_local_assign(
        &mut self,
        lid: LocalId,
        target: ExprId,
        op: AssignOp,
        sp: Span,
    ) {
        if !self.validate_assign_mutability(lid, sp) {
            return;
        }
        if !self.validate_assign_not_borrowed(lid, sp) {
            return;
        }
        self.apply_direct_assign(lid, target, op, sp);
    }

    fn validate_assign_mutability(&mut self, lid: LocalId, sp: Span) -> bool {
        let linfo = &self.ctx.checked.locals[lid.0 as usize];
        if linfo.mutable {
            return true;
        }
        let name = self.local_name(lid).to_string();
        let param_cnt = self.ctx.env.funcs[self.ctx.checked.func_id.0 as usize].params.len();
        let mut diag = Diagnostic::error(
            "E0384",
            sp,
            format!("cannot assign twice to immutable variable `{name}`"),
        )
        .with_secondary(linfo.span, "first binding occurs here")
        .with_help(format!("consider making this binding mutable: `let mut {name}`"));
        if (lid.0 as usize) >= param_cnt && linfo.span.end > linfo.span.start {
            diag = diag.with_suggested_fix(
                format!("make `{name}` mutable"),
                format!("mut {name}"),
                linfo.span,
            );
        }
        self.diags.push(diag);
        false
    }

    fn validate_assign_not_borrowed(&mut self, lid: LocalId, sp: Span) -> bool {
        let Some(loan) = self.loans.iter().find(|l| l.target == lid).copied() else {
            return true;
        };
        self.diags.push(
            Diagnostic::error(
                "E0506",
                sp,
                format!(
                    "cannot assign to `{}` because it is borrowed",
                    self.local_name(lid)
                ),
            )
            .with_secondary(loan.span, "borrow occurs here"),
        );
        false
    }

    fn apply_direct_assign(&mut self, lid: LocalId, target: ExprId, op: AssignOp, sp: Span) {
        let is_whole = matches!(self.ctx.ast.expr(target), Expr::Var(_))
            && matches!(op, AssignOp::Assign);
        if is_whole {
            self.states[lid.0 as usize] = MoveState::Valid;
        } else if let MoveState::Moved(mv_sp) = self.states[lid.0 as usize] {
            self.diags.push(
                Diagnostic::error(
                    "E0382",
                    sp,
                    format!("use of moved value `{}`", self.local_name(lid)),
                )
                .with_secondary(mv_sp, "value moved here"),
            );
        }
    }

    fn check_through_ref_assign(
        &mut self,
        root_ref: LocalId,
        all_mut_refs: bool,
        sp: Span,
    ) {
        if let MoveState::Moved(mv_sp) = self.states[root_ref.0 as usize] {
            self.diags.push(
                Diagnostic::error(
                    "E0382",
                    sp,
                    format!(
                        "use of moved mutable reference `{}`",
                        self.local_name(root_ref)
                    ),
                )
                .with_secondary(mv_sp, "reference moved here"),
            );
            return;
        }
        if !all_mut_refs {
            self.diags.push(
                Diagnostic::error(
                    "E0594",
                    sp,
                    format!(
                        "cannot assign through `{}`, which is behind an immutable `&` reference",
                        self.local_name(root_ref)
                    ),
                )
                .with_help("change the reference type to `&mut`"),
            );
            return;
        }
        let _ = self.validate_assign_not_borrowed(root_ref, sp);
    }
}
