// SPDX-License-Identifier: Apache-2.0

use crate::ast::{Block, Expr, ExprId, MatchArm, Span, UnOp};
use crate::sema::TypeId;
use crate::span::Diagnostic;

use super::state::{BorrowChecker, MoveState, PlaceBase};

impl<'a> BorrowChecker<'a> {
    pub(super) fn check_value_expr(&mut self, eid: ExprId, borrow_hold_until: u32) {
        let sp = self.ctx.ast.expr_span(eid);
        match self.ctx.ast.expr(eid) {
            Expr::MethodCall { .. }
            | Expr::PathCall { .. }
            | Expr::Call { .. }
            | Expr::StructInit { .. } => {
                self.check_call_like_value(eid, borrow_hold_until, sp);
            }
            Expr::Block(blk) => {
                let _ = self.check_block(blk);
            }
            Expr::Closure { is_move, body, .. } => {
                let saved_loans = self.loans.clone();
                let pre_states = self.states.clone();
                let hold = if !*is_move { Some(borrow_hold_until) } else { None };
                let _ = self.check_block_with_hold(body, hold);
                if !*is_move {
                    self.states = pre_states.clone();
                }
                self.extend_closure_loans(eid, sp, &saved_loans, &pre_states, borrow_hold_until);
            }
            Expr::If {
                cond,
                then_blk,
                else_expr,
            } => self.check_if_value(*cond, then_blk, else_expr.as_ref(), borrow_hold_until),
            Expr::Match { scrutinee, arms } => {
                self.check_match_value(eid, *scrutinee, arms, borrow_hold_until);
            }
            _ => self.check_simple_value_expr(eid, borrow_hold_until, sp),
        }
    }

    fn check_simple_value_expr(&mut self, eid: ExprId, borrow_hold_until: u32, sp: Span) {
        match self.ctx.ast.expr(eid) {
            Expr::Int(_) | Expr::Float(_) | Expr::Bool(_) | Expr::Str(_) | Expr::Unit => {}
            Expr::Var(_) => {
                let cur_step = self.step_of(eid);
                self.expire_loans(cur_step);
                if let Some(lid) = self.ctx.checked.meta(eid).local {
                    self.consume_or_copy_local(lid, sp);
                }
            }
            Expr::Field { base, .. } => self.check_field_like_expr(eid, *base, sp),
            Expr::Borrow { mutable, expr } => {
                let cur_step = self.step_of(eid);
                self.expire_loans(cur_step);
                let hold = borrow_hold_until.max(cur_step);
                self.create_borrow(*expr, *mutable, sp, hold);
            }
            Expr::Unary {
                op: UnOp::Deref,
                expr,
            } => self.check_deref_value(eid, *expr, sp),
            Expr::Unary { expr, .. } => {
                let es = self.step_of(*expr);
                self.check_value_expr(*expr, es);
            }
            Expr::Binary { lhs, rhs, .. } => {
                let ls = self.step_of(*lhs);
                self.check_value_expr(*lhs, ls);
                let rs = self.step_of(*rhs);
                self.check_value_expr(*rhs, rs);
            }
            Expr::Try(expr) => {
                let es = self.step_of(*expr);
                self.check_value_expr(*expr, es);
            }
            _ => {}
        }
    }

    fn check_deref_value(&mut self, eid: ExprId, expr: ExprId, sp: Span) {
        let cur_step = self.step_of(eid);
        self.expire_loans(cur_step);
        let out_ty = self.ctx.checked.meta(eid).ty;
        match self.analyze_place(expr) {
            PlaceBase::DirectLocal(ref_lid) => {
                if let MoveState::Moved(mv_sp) = self.states[ref_lid.0 as usize] {
                    self.diags.push(
                        Diagnostic::error(
                            "E0382",
                            sp,
                            format!(
                                "use of moved reference `{}`",
                                self.local_name(ref_lid)
                            ),
                        )
                        .with_secondary(mv_sp, "reference moved here"),
                    );
                } else {
                    self.check_deref_mutable_loan(ref_lid, sp);
                    if !self.ctx.env.is_copy(out_ty) {
                        self.diags.push(
                            Diagnostic::error(
                                "E0507",
                                sp,
                                format!(
                                    "cannot move out of `*{}`, which is behind a reference",
                                    self.local_name(ref_lid)
                                ),
                            )
                            .with_help("implement `#[derive(Copy)]` if copying is intended"),
                        );
                    }
                }
            }
            _ => {
                let es = self.step_of(expr);
                self.check_value_expr(expr, es);
            }
        }
    }

    fn check_if_value(
        &mut self,
        cond: ExprId,
        then_blk: &Block,
        else_expr: Option<&ExprId>,
        hold_until: u32,
    ) {
        let cs = self.step_of(cond);
        self.check_value_expr(cond, cs);
        let saved_states = self.states.clone();
        let saved_loans = self.loans.clone();
        let then_div = self.check_block_with_hold(then_blk, Some(hold_until));
        let (after_then_states, after_then_loans) = (self.states.clone(), self.loans.clone());
        self.states = saved_states;
        self.loans = saved_loans.clone();
        let else_div = if let Some(&el) = else_expr {
            self.check_value_expr(el, self.step_of(el).max(hold_until));
            self.ctx.checked.meta(el).ty == TypeId::NEVER
        } else {
            false
        };
        let (after_else_states, after_else_loans) = (self.states.clone(), self.loans.clone());
        self.loans = saved_loans;
        if !then_div { Self::merge_branch_loans(&mut self.loans, &after_then_loans); }
        if !else_div { Self::merge_branch_loans(&mut self.loans, &after_else_loans); }

        let pairs = after_then_states.iter().zip(&after_else_states);
        for (st, (&then_st, &else_st)) in self.states.iter_mut().zip(pairs) {
            *st = match (then_div, else_div) {
                (true, false) => else_st,
                (false, true) => then_st,
                _ => match (then_st, else_st) {
                    (MoveState::Moved(s), _) | (_, MoveState::Moved(s)) => MoveState::Moved(s),
                    _ => MoveState::Valid,
                },
            };
        }
    }

    fn check_match_value(&mut self, eid: ExprId, scrutinee: ExprId, arms: &[MatchArm], hold_until: u32) {
        self.check_value_expr(scrutinee, self.step_of(scrutinee));
        let (saved_states, saved_loans) = (self.states.clone(), self.loans.clone());
        let (mut merged, mut merged_loans) = (saved_states.clone(), saved_loans.clone());
        for (arm_idx, arm) in arms.iter().enumerate() {
            self.states = saved_states.clone();
            self.loans = saved_loans.clone();
            if let Some(blid) = self.ctx.checked.arm_binding(eid, arm_idx) {
                self.states[blid.0 as usize] = MoveState::Valid;
            }
            self.check_value_expr(arm.body, self.step_of(arm.body).max(hold_until));
            if self.ctx.checked.meta(arm.body).ty != TypeId::NEVER {
                Self::merge_branch_loans(&mut merged_loans, &self.loans);
                for (m, &st) in merged.iter_mut().zip(&self.states) {
                    if let MoveState::Moved(s) = st { *m = MoveState::Moved(s); }
                }
            }
        }
        self.states = merged;
        self.loans = merged_loans;
    }
}
