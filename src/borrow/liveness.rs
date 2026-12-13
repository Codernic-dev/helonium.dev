// SPDX-License-Identifier: Apache-2.0

use std::collections::HashMap;

use crate::ast::{Ast, Block, ExprId, Stmt, StmtId};
use crate::sema::CheckedFn;

use super::state::LivenessData;

pub(super) struct LivenessPass<'a> {
    pub(super) ast: &'a Ast,
    pub(super) checked: &'a CheckedFn,
    pub(super) step: u32,
    pub(super) expr_step: Vec<u32>,
    pub(super) extra_step: HashMap<ExprId, u32>,
    pub(super) last_use: Vec<u32>,
}

impl<'a> LivenessPass<'a> {
    pub(super) fn new(ast: &'a Ast, checked: &'a CheckedFn) -> Self {
        let expr_len = checked.expr_meta.len();
        let local_len = checked.locals.len();
        Self {
            ast,
            checked,
            step: 0,
            expr_step: vec![0; expr_len],
            extra_step: HashMap::new(),
            last_use: vec![0; local_len],
        }
    }

    pub(super) fn finish(self) -> LivenessData {
        LivenessData {
            expr_step: self.expr_step,
            extra_step: self.extra_step,
            last_use: self.last_use,
        }
    }

    #[inline]
    pub(super) fn set_step(&mut self, eid: ExprId) {
        let idx = eid.0.wrapping_sub(self.checked.expr_base) as usize;
        if idx < self.expr_step.len() {
            self.expr_step[idx] = self.step;
        } else {
            self.extra_step.insert(eid, self.step);
        }
    }

    pub(super) fn visit_block(&mut self, blk: &Block) {
        for &sid in &blk.stmts {
            self.visit_stmt(sid);
        }
        if let Some(tail) = blk.tail {
            self.visit_expr(tail);
        }
    }

    pub(super) fn visit_stmt(&mut self, sid: StmtId) {
        match self.ast.stmt(sid) {
            Stmt::Let { init, .. } => {
                self.visit_expr(*init);
                self.step += 1;
            }
            Stmt::Assign { target, value, .. } => {
                self.visit_assign_target(*target);
                self.visit_expr(*value);
                self.step += 1;
            }
            Stmt::While { cond, body } => self.visit_while_stmt(*cond, body),
            Stmt::Loop { body } => self.visit_loop_stmt(body),
            Stmt::Return(opt_e) => {
                if let Some(e) = opt_e {
                    self.visit_expr(*e);
                }
                self.step += 1;
            }
            Stmt::Break | Stmt::Continue | Stmt::Expr(_) => {
                if let Stmt::Expr(e) = self.ast.stmt(sid) {
                    self.visit_expr(*e);
                }
                self.step += 1;
            }
        }
    }

    fn visit_while_stmt(&mut self, cond: ExprId, body: &Block) {
        let loop_start = self.step;
        self.visit_expr(cond);
        self.visit_block(body);
        let loop_end = self.step;
        self.extend_loop_liveness(loop_start, loop_end);
    }

    fn visit_loop_stmt(&mut self, body: &Block) {
        let loop_start = self.step;
        self.visit_block(body);
        let loop_end = self.step;
        self.extend_loop_liveness(loop_start, loop_end);
    }

    fn extend_loop_liveness(&mut self, loop_start: u32, loop_end: u32) {
        for lu in &mut self.last_use {
            if *lu >= loop_start && *lu <= loop_end {
                *lu = loop_end;
            }
        }
    }
}
