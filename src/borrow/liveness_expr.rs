// SPDX-License-Identifier: Apache-2.0

use crate::ast::{Expr, ExprId, UnOp};
use crate::sema::TypeId;

use super::liveness::LivenessPass;

impl<'a> LivenessPass<'a> {
    pub(super) fn visit_assign_target(&mut self, eid: ExprId) {
        self.step += 1;
        self.set_step(eid);
        match self.ast.expr(eid) {
            Expr::Var(_) => {}
            Expr::Unary {
                op: UnOp::Deref,
                expr,
            } => self.visit_expr(*expr),
            Expr::Field { base, .. } => {
                let base_ty = self.checked.meta(*base).ty;
                if matches!(self.ast.expr(*base), Expr::Var(_)) {
                    if let Some(lid) = self.checked.meta(*base).local {
                        if base_ty != TypeId::ERROR {
                            self.step += 1;
                            self.last_use[lid.0 as usize] = self.step;
                        }
                    }
                } else {
                    self.visit_assign_target(*base);
                }
            }
            _ => self.visit_expr(eid),
        }
    }

    pub(super) fn visit_expr(&mut self, eid: ExprId) {
        match self.ast.expr(eid) {
            Expr::Int(_) | Expr::Float(_) | Expr::Bool(_) | Expr::Str(_) | Expr::Unit => {}
            Expr::Var(_) => {
                if let Some(lid) = self.checked.meta(eid).local {
                    self.step += 1;
                    self.last_use[lid.0 as usize] = self.step;
                }
            }
            Expr::Field { base, .. } => self.visit_expr(*base),
            Expr::Borrow { expr, .. } => self.visit_borrow_place(*expr),
            Expr::Unary { expr, .. } => self.visit_expr(*expr),
            Expr::Binary { lhs, rhs, .. } => {
                self.visit_expr(*lhs);
                self.visit_expr(*rhs);
            }
            Expr::Try(e) => self.visit_expr(*e),
            Expr::StructInit { .. }
            | Expr::PathCall { .. }
            | Expr::MethodCall { .. }
            | Expr::Call { .. } => self.visit_call_like_expr(eid),
            Expr::Block(_) | Expr::Closure { .. } | Expr::If { .. } | Expr::Match { .. } => {
                self.visit_control_expr(eid);
            }
            Expr::Hole => {}
        }
        self.step += 1;
        self.set_step(eid);
    }

    fn visit_call_like_expr(&mut self, eid: ExprId) {
        match self.ast.expr(eid) {
            Expr::StructInit { fields, .. } => {
                for (_, fe, _) in fields {
                    self.visit_expr(*fe);
                }
            }
            Expr::PathCall { args, .. } | Expr::Call { args, .. } => {
                for &a in args {
                    self.visit_expr(a);
                }
                if let Some(crate::sema::CallKind::ClosureCall { local_id }) = self.checked.meta(eid).call {
                    self.step += 1;
                    self.last_use[local_id.0 as usize] = self.step;
                }
            }
            Expr::MethodCall { receiver, args, .. } => {
                self.visit_expr(*receiver);
                for &a in args {
                    self.visit_expr(a);
                }
                self.touch_root_local(*receiver);
            }
            _ => {}
        }
    }

    fn visit_control_expr(&mut self, eid: ExprId) {
        match self.ast.expr(eid) {
            Expr::Block(blk) | Expr::Closure { body: blk, .. } => self.visit_block(blk),
            Expr::If {
                cond,
                then_blk,
                else_expr,
            } => {
                self.visit_expr(*cond);
                self.visit_block(then_blk);
                if let Some(el) = else_expr {
                    self.visit_expr(*el);
                }
            }
            Expr::Match { scrutinee, arms } => {
                self.visit_expr(*scrutinee);
                for arm in arms {
                    self.visit_expr(arm.body);
                }
            }
            _ => {}
        }
    }

    fn visit_borrow_place(&mut self, eid: ExprId) {
        match self.ast.expr(eid) {
            Expr::Var(_) => {
                if let Some(lid) = self.checked.meta(eid).local {
                    self.step += 1;
                    let _ = lid;
                }
            }
            Expr::Field { base, .. } => self.visit_borrow_place(*base),
            Expr::Unary {
                op: UnOp::Deref,
                expr,
            } => self.visit_expr(*expr),
            _ => self.visit_expr(eid),
        }
    }

    fn touch_root_local(&mut self, eid: ExprId) {
        match self.ast.expr(eid) {
            Expr::Var(_) => {
                if let Some(lid) = self.checked.meta(eid).local {
                    self.step += 1;
                    self.last_use[lid.0 as usize] = self.step;
                }
            }
            Expr::Field { base, .. } => self.touch_root_local(*base),
            Expr::Unary {
                op: UnOp::Deref,
                expr,
            } => self.touch_root_local(*expr),
            _ => {}
        }
    }
}
