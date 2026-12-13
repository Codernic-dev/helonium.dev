// SPDX-License-Identifier: Apache-2.0

use crate::ast::{Ast, BinOp, Block, Expr, ExprId};
use crate::intern::Interner;
use crate::sema::{CheckedFn, GlobalEnv};
use crate::span::{Diagnostic, FileRole, Span};

use super::complexity::exprs_syntactically_equal;

pub(super) struct OracleScanContext<'a> {
    pub(super) ast: &'a Ast,
    pub(super) env: &'a GlobalEnv,
    pub(super) interner: &'a Interner,
    pub(super) cf: &'a CheckedFn,
}

pub(super) struct OracleScanTarget<'a> {
    pub(super) role: FileRole,
    pub(super) enforce_layers: bool,
    pub(super) is_pure_fn: bool,
    pub(super) fn_name: &'a str,
}

#[derive(Default)]
pub(super) struct OracleScanResults {
    pub(super) assert_count: usize,
    pub(super) subject_calls: usize,
}

pub(super) struct FnBodyOracleScan<'a> {
    pub(super) ctx: OracleScanContext<'a>,
    pub(super) target: OracleScanTarget<'a>,
    pub(super) results: OracleScanResults,
    pub(super) diags: &'a mut Vec<Diagnostic>,
}

impl<'a> FnBodyOracleScan<'a> {
    pub(super) fn visit_block(&mut self, blk: &Block) {
        for &sid in &blk.stmts {
            match self.ctx.ast.stmt(sid) {
                crate::ast::Stmt::Let { init, .. } => self.visit_expr(*init),
                crate::ast::Stmt::Assign { target, value, .. } => {
                    self.visit_expr(*target);
                    self.visit_expr(*value);
                }
                crate::ast::Stmt::While { cond, body } => {
                    self.visit_expr(*cond);
                    self.visit_block(body);
                }
                crate::ast::Stmt::Loop { body } => self.visit_block(body),
                crate::ast::Stmt::Return(Some(e)) | crate::ast::Stmt::Expr(e) => {
                    self.visit_expr(*e);
                }
                crate::ast::Stmt::Return(None)
                | crate::ast::Stmt::Break
                | crate::ast::Stmt::Continue => {}
            }
        }
        if let Some(tail) = blk.tail {
            self.visit_expr(tail);
        }
    }

    pub(super) fn visit_expr(&mut self, eid: ExprId) {
        let sp = self.ctx.ast.expr_span(eid);
        if let Some(ck) = self.ctx.cf.meta(eid).call {
            self.check_call_kind(ck, eid, sp);
        }
        self.check_expr_structure(eid, sp);
    }

    fn check_expr_structure(&mut self, eid: ExprId, sp: Span) {
        match self.ctx.ast.expr(eid) {
            Expr::Str(sym) => self.check_placeholder_str(*sym, sp),
            Expr::Binary { op, lhs, rhs } => {
                self.check_tautological_cmp(*op, *lhs, *rhs, sp);
                self.visit_expr(*lhs);
                self.visit_expr(*rhs);
            }
            Expr::Unary { expr, .. } | Expr::Borrow { expr, .. } | Expr::Try(expr) => self.visit_expr(*expr),
            Expr::Field { base, .. } => self.visit_expr(*base),
            Expr::StructInit { .. }
            | Expr::PathCall { .. }
            | Expr::Call { .. }
            | Expr::MethodCall { .. } => self.check_call_and_struct_structure(eid),
            Expr::Block(blk) | Expr::Closure { body: blk, .. } => self.visit_block(blk),
            Expr::If { cond, then_blk, else_expr } => {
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
            Expr::Int(_) | Expr::Float(_) | Expr::Bool(_) | Expr::Unit | Expr::Var(_) | Expr::Hole => {}
        }
    }

    fn check_call_and_struct_structure(&mut self, eid: ExprId) {
        match self.ctx.ast.expr(eid) {
            Expr::StructInit { fields, .. } => {
                for (_, fe, _) in fields {
                    self.visit_expr(*fe);
                }
            }
            Expr::PathCall { args, .. } | Expr::Call { args, .. } => {
                for &a in args {
                    self.visit_expr(a);
                }
            }
            Expr::MethodCall { receiver, args, .. } => {
                self.visit_expr(*receiver);
                for &a in args {
                    self.visit_expr(a);
                }
            }
            _ => {}
        }
    }

    fn check_placeholder_str(&mut self, sym: crate::intern::Sym, sp: Span) {
        if !matches!(self.target.role, FileRole::Prod | FileRole::Domain) && !self.target.role.is_ui() {
            return;
        }
        let s = self.ctx.interner.resolve(sym).trim().to_ascii_lowercase();
        let is_placeholder = matches!(
            s.as_str(),
            "todo"
                | "fixme"
                | "unimplemented"
                | "not implemented"
                | "not yet implemented"
                | "coming soon"
                | "placeholder"
        ) || s.starts_with("todo:")
            || s.starts_with("fixme:");
        if is_placeholder {
            self.diags.push(
                Diagnostic::error(
                    "O201",
                    sp,
                    format!(
                        "Oracle Anti-Vaporware Violation: placeholder string literal `\"{}\"` in production code",
                        self.ctx.interner.resolve(sym)
                    ),
                )
                .with_help("replace placeholder strings with real implementation output"),
            );
        }
    }

    fn check_tautological_cmp(&mut self, op: BinOp, lhs: ExprId, rhs: ExprId, sp: Span) {
        if matches!(op, BinOp::Eq | BinOp::Ne)
            && exprs_syntactically_equal(self.ctx.ast, lhs, rhs)
        {
            self.diags.push(Diagnostic::error(
                "O103",
                sp,
                "Oracle AI Anti-Cheat: tautological comparison (`x == x` / `x != x`) always evaluates to a constant",
            ));
        }
    }
}
