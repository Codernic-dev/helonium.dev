// SPDX-License-Identifier: Apache-2.0

use crate::ast::{AssignOp, Block, Expr, ExprId, Stmt, StmtId};
use crate::intern::Sym;
use crate::sema::{LocalId, TypeId};
use crate::span::Diagnostic;

use super::state::{BorrowChecker, MoveState};

impl<'a> BorrowChecker<'a> {
    pub(super) fn check_block(&mut self, blk: &Block) -> bool {
        self.check_block_with_hold(blk, None)
    }

    pub(super) fn check_block_with_hold(&mut self, blk: &Block, hold_until: Option<u32>) -> bool {
        for &sid in &blk.stmts {
            if self.check_stmt(sid) {
                return true;
            }
        }
        if let Some(tail) = blk.tail {
            let t_end = self.step_of(tail).max(hold_until.unwrap_or(0));
            self.check_value_expr(tail, t_end);
            self.ctx.checked.meta(tail).ty == TypeId::NEVER
        } else {
            false
        }
    }

    pub(super) fn check_stmt(&mut self, sid: StmtId) -> bool {
        let stmt = self.ctx.ast.stmt(sid).clone();
        match stmt {
            Stmt::Let { name, init, .. } => {
                self.check_let_stmt(sid, name, init);
                false
            }
            Stmt::Assign { target, op, value } => {
                self.check_assign_stmt(target, op, value);
                false
            }
            Stmt::While { cond, body } => {
                self.check_while_stmt(cond, &body);
                false
            }
            Stmt::Loop { body } => self.check_loop_stmt(&body),
            Stmt::Return(opt_e) => {
                if let Some(e) = opt_e {
                    let s = self.step_of(e);
                    self.check_value_expr(e, s);
                    self.check_return_escape(e, self.ctx.ast.expr_span(e));
                }
                true
            }
            Stmt::Break => true,
            Stmt::Continue => {
                self.check_loop_continue_moves();
                true
            }
            Stmt::Expr(e) => {
                let s = self.step_of(e);
                self.check_value_expr(e, s);
                self.ctx.checked.meta(e).ty == TypeId::NEVER
            }
        }
    }

    fn ast_stmt(&self, sid: StmtId) -> &Stmt {
        self.ctx.ast.stmt(sid)
    }

    fn check_let_stmt(&mut self, sid: StmtId, name: Sym, init: ExprId) {
        let bound_lid = self.find_let_local(sid, name);
        let init_end = self.step_of(init);
        let hold_until = bound_lid
            .filter(|&lid| self.ty_contains_ref(self.ctx.checked.locals[lid.0 as usize].ty))
            .map(|lid| self.live.last_use[lid.0 as usize].max(init_end))
            .unwrap_or(init_end);
        self.check_value_expr(init, hold_until);
        if let Some(lid) = bound_lid {
            self.states[lid.0 as usize] = MoveState::Valid;
            self.record_let_origin(lid, init);
        }
    }

    fn check_assign_stmt(&mut self, target: ExprId, op: AssignOp, value: ExprId) {
        let val_end = self.step_of(value);
        let hold_until = if let Expr::Var(_) = self.ctx.ast.expr(target) {
            self.ctx
                .checked
                .meta(target)
                .local
                .filter(|&lid| self.ty_contains_ref(self.ctx.checked.locals[lid.0 as usize].ty))
                .map(|lid| self.live.last_use[lid.0 as usize].max(val_end))
                .unwrap_or(val_end)
        } else {
            val_end
        };

        self.check_value_expr(value, hold_until);
        let val_has_ref = self.ty_contains_ref(self.ctx.checked.meta(value).ty);
        let assign_step = self.step_of(target).max(val_end);
        self.expire_loans(if val_has_ref { assign_step } else { assign_step + 1 });
        self.check_assignment(target, op);
        if let Expr::Var(_) = self.ctx.ast.expr(target) {
            if let Some(lid) = self.ctx.checked.meta(target).local {
                self.record_let_origin(lid, value);
            }
        }
    }

    fn check_while_stmt(&mut self, cond: ExprId, body: &Block) {
        let c_end = self.step_of(cond);
        self.check_value_expr(cond, c_end);
        let saved = self.states.clone();
        self.loop_saved.push((body.span.start, saved.clone()));
        let _ = self.check_block(body);
        self.loop_saved.pop();
        for (i, (&saved_st, &cur_st)) in saved.iter().zip(&self.states).enumerate() {
            if let (MoveState::Valid, MoveState::Moved(mv_sp)) = (saved_st, cur_st) {
                if self.ctx.checked.locals[i].span.start < body.span.start {
                    let lid = LocalId(i as u32);
                    self.diags.push(
                        Diagnostic::error(
                            "E0382",
                            mv_sp,
                            format!(
                                "value `{}` moved inside loop in previous iteration",
                                self.local_name(lid)
                            ),
                        )
                        .with_help(
                            "re-initialize the variable every iteration, borrow with `&`, or add `#[derive(Copy)]`",
                        ),
                    );
                }
            }
        }
    }

    fn check_loop_stmt(&mut self, body: &Block) -> bool {
        let saved = self.states.clone();
        self.loop_saved.push((body.span.start, saved.clone()));
        let diverged = self.check_block(body);
        self.loop_saved.pop();
        if !diverged {
            for (i, (&saved_st, &cur_st)) in saved.iter().zip(&self.states).enumerate() {
                if let (MoveState::Valid, MoveState::Moved(mv_sp)) = (saved_st, cur_st) {
                    if self.ctx.checked.locals[i].span.start < body.span.start {
                        let lid = LocalId(i as u32);
                        self.diags.push(Diagnostic::error(
                            "E0382",
                            mv_sp,
                            format!(
                                "value `{}` moved inside loop across iterations",
                                self.local_name(lid)
                            ),
                        ));
                    }
                }
            }
        }
        false
    }

    fn find_let_local(&self, sid: StmtId, name: Sym) -> Option<LocalId> {
        if let Stmt::Let { name_span, .. } = self.ast_stmt(sid) {
            self.ctx
                .checked
                .locals
                .iter()
                .enumerate()
                .find(|(_, info)| info.name == name && info.span == *name_span)
                .map(|(i, _)| LocalId(i as u32))
        } else {
            None
        }
    }
}
