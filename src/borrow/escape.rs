// SPDX-License-Identifier: Apache-2.0

use crate::ast::{Expr, ExprId};
use crate::sema::LocalId;
use crate::span::{Diagnostic, Span};

use super::state::{BorrowChecker, Loan, MoveState, PlaceBase};

impl<'a> BorrowChecker<'a> {
    pub(super) fn origin_stack_borrow(&self, eid: ExprId) -> Option<Span> {
        match self.ctx.ast.expr(eid) {
            Expr::Borrow { expr, .. } => match self.analyze_place(*expr) {
                PlaceBase::DirectLocal(_) => Some(self.ctx.ast.expr_span(eid)),
                PlaceBase::ThroughRef { root_ref, .. } => self.ref_origins[root_ref.0 as usize],
                PlaceBase::Other => None,
            },
            Expr::Var(_) => self.ctx.checked.meta(eid).local.and_then(|l| self.ref_origins[l.0 as usize]),
            Expr::Field { base, .. } => self.origin_stack_borrow(*base),
            Expr::Block(blk) => blk.tail.and_then(|t| self.origin_stack_borrow(t)),
            Expr::If { then_blk, else_expr, .. } => then_blk.tail
                .and_then(|t| self.origin_stack_borrow(t))
                .or_else(|| else_expr.and_then(|el| self.origin_stack_borrow(el))),
            Expr::Match { arms, .. } => arms.iter().find_map(|arm| self.origin_stack_borrow(arm.body)),
            Expr::StructInit { fields, .. } => fields.iter().find_map(|(_, fe, _)| self.origin_stack_borrow(*fe)),
            Expr::Closure { is_move: false, .. } => self.closure_ref_capture_span(eid),
            _ => None,
        }
    }

    fn closure_ref_capture_span(&self, eid: ExprId) -> Option<Span> {
        let cid = self.ctx.checked.meta(eid).closure_id?;
        self.ctx.closures.defs[cid as usize]
            .captures
            .iter()
            .any(|c| c.by_ref)
            .then(|| self.ctx.ast.expr_span(eid))
    }

    pub(super) fn record_let_origin(&mut self, lid: LocalId, init: ExprId) {
        self.ref_origins[lid.0 as usize] = self.origin_stack_borrow(init);
    }

    pub(super) fn check_return_escape(&mut self, eid: ExprId, sp: Span) {
        let ret_ty = self.ctx.env.funcs[self.ctx.checked.func_id.0 as usize].ret_ty;
        if !self.ty_contains_ref(ret_ty) {
            return;
        }
        if let Some(borrow_sp) = self.origin_stack_borrow(eid) {
            self.diags.push(
                Diagnostic::error(
                    "E0515",
                    sp,
                    "cannot return value referencing local variable",
                )
                .with_secondary(borrow_sp, "reference to local variable created here")
                .with_help("return an owned value instead of borrowing a local stack binding"),
            );
        }
    }

    pub(super) fn merge_branch_loans(dst: &mut Vec<Loan>, branch: &[Loan]) {
        for &loan in branch {
            if let Some(existing) = dst
                .iter_mut()
                .find(|l| l.target == loan.target && l.mutable == loan.mutable)
            {
                existing.expires_at = existing.expires_at.max(loan.expires_at);
            } else {
                dst.push(loan);
            }
        }
    }

    pub(super) fn check_loop_continue_moves(&mut self) {
        let Some((body_start, saved)) = self.loop_saved.last() else {
            return;
        };
        let body_start = *body_start;
        for (i, (&saved_st, &cur_st)) in saved.iter().zip(&self.states).enumerate() {
            if let (MoveState::Valid, MoveState::Moved(mv_sp)) = (saved_st, cur_st) {
                if self.ctx.checked.locals[i].span.start < body_start {
                    let lid = LocalId(i as u32);
                    self.diags.push(
                        Diagnostic::error(
                            "E0382",
                            mv_sp,
                            format!(
                                "value `{}` moved before `continue` in loop",
                                self.local_name(lid)
                            ),
                        )
                        .with_help(
                            "re-initialize the variable before `continue`, borrow with `&`, or add `#[derive(Copy)]`",
                        ),
                    );
                }
            }
        }
    }

    pub(super) fn extend_closure_loans(
        &mut self,
        eid: ExprId,
        closure_sp: Span,
        saved_loans: &[Loan],
        pre_states: &[MoveState],
        hold_until: u32,
    ) {
        let is_move = matches!(self.ctx.ast.expr(eid), Expr::Closure { is_move: true, .. });
        if !is_move {
            let mut merged = saved_loans.to_vec();
            for &loan in &self.loans {
                if self.ctx.checked.locals[loan.target.0 as usize].span.start < closure_sp.start {
                    let mut kept = loan;
                    kept.expires_at = kept.expires_at.max(hold_until);
                    Self::merge_branch_loans(&mut merged, &[kept]);
                }
            }
            self.loans = merged;
        } else {
            self.loans = saved_loans.to_vec();
        }
        self.expire_loans(self.step_of(eid));
        self.apply_closure_captures(eid, closure_sp, saved_loans, pre_states, hold_until);
    }

    fn apply_closure_captures(
        &mut self,
        eid: ExprId,
        closure_sp: Span,
        saved_loans: &[Loan],
        pre_states: &[MoveState],
        hold_until: u32,
    ) {
        let Some(cid) = self.ctx.checked.meta(eid).closure_id else { return; };
        let caps = self.ctx.closures.defs[cid as usize].captures.clone();
        let hold = hold_until.max(self.step_of(eid));
        for cap in caps {
            if cap.by_ref {
                let conflicts = if cap.mutable {
                    self.validate_mutable_borrow_conflicts(cap.outer_local, closure_sp)
                } else {
                    self.validate_shared_borrow_conflicts(cap.outer_local, closure_sp)
                };
                if !conflicts {
                    let loan = Loan { target: cap.outer_local, mutable: cap.mutable, span: closure_sp, expires_at: hold };
                    Self::merge_branch_loans(&mut self.loans, &[loan]);
                }
            } else {
                let idx = cap.outer_local.0 as usize;
                if matches!(pre_states.get(idx), Some(MoveState::Moved(_))) || matches!(self.states[idx], MoveState::Valid) {
                    self.consume_or_copy_local(cap.outer_local, closure_sp);
                    if let Some(origin_sp) = self.ref_origins[idx] {
                        for &loan in saved_loans {
                            if loan.span == origin_sp {
                                let mut ext = loan;
                                ext.expires_at = ext.expires_at.max(hold);
                                Self::merge_branch_loans(&mut self.loans, &[ext]);
                            }
                        }
                    }
                }
            }
        }
    }

    pub(super) fn check_closure_callee_valid(&mut self, lid: LocalId, sp: Span) {
        if let MoveState::Moved(mv_sp) = self.states[lid.0 as usize] {
            self.diags.push(
                Diagnostic::error("E0382", sp, format!("use of moved closure `{}`", self.local_name(lid)))
                    .with_secondary(mv_sp, "closure moved here"),
            );
            return;
        }
        self.check_deref_mutable_loan(lid, sp);
    }

    pub(super) fn check_deref_mutable_loan(&mut self, lid: LocalId, sp: Span) {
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
                        "cannot use `{}` because it is mutably borrowed",
                        self.local_name(lid)
                    ),
                )
                .with_secondary(loan.span, "mutable borrow occurs here"),
            );
        }
    }
}
