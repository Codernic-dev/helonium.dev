// SPDX-License-Identifier: Apache-2.0

use crate::ast::{Ast, BinOp, Block, Expr, ExprId, Pattern, Stmt, StmtId, UnOp};

pub(super) struct ComplexityMetrics {
    pub(super) max_nesting: usize,
    pub(super) complexity: usize,
}

pub(super) fn measure_block_complexity(
    ast: &Ast,
    blk: &Block,
    depth: usize,
    out: &mut ComplexityMetrics,
) {
    out.max_nesting = out.max_nesting.max(depth);
    for &sid in &blk.stmts {
        measure_stmt_complexity(ast, sid, depth, out);
    }
    if let Some(tail) = blk.tail {
        measure_expr_complexity(ast, tail, depth, out);
    }
}

fn measure_stmt_complexity(
    ast: &Ast,
    sid: StmtId,
    depth: usize,
    out: &mut ComplexityMetrics,
) {
    match ast.stmt(sid) {
        Stmt::Let { init, .. } => measure_expr_complexity(ast, *init, depth, out),
        Stmt::Assign { target, value, .. } => {
            measure_expr_complexity(ast, *target, depth, out);
            measure_expr_complexity(ast, *value, depth, out);
        }
        Stmt::While { cond, body } => {
            out.complexity += 1;
            measure_expr_complexity(ast, *cond, depth, out);
            measure_block_complexity(ast, body, depth + 1, out);
        }
        Stmt::Loop { body } => {
            out.complexity += 1;
            measure_block_complexity(ast, body, depth + 1, out);
        }
        Stmt::Return(Some(e)) | Stmt::Expr(e) => measure_expr_complexity(ast, *e, depth, out),
        Stmt::Return(None) | Stmt::Break | Stmt::Continue => {}
    }
}

pub(super) fn measure_expr_complexity(
    ast: &Ast,
    eid: ExprId,
    depth: usize,
    out: &mut ComplexityMetrics,
) {
    match ast.expr(eid) {
        Expr::If { .. } | Expr::Match { .. } => {
            measure_branch_expr_complexity(ast, eid, depth, out);
        }
        Expr::Block(blk) | Expr::Closure { body: blk, .. } => measure_block_complexity(ast, blk, depth + 1, out),
        Expr::Binary { op, lhs, rhs } => {
            if matches!(op, BinOp::And | BinOp::Or) {
                out.complexity += 1;
            }
            measure_expr_complexity(ast, *lhs, depth, out);
            measure_expr_complexity(ast, *rhs, depth, out);
        }
        Expr::Unary { expr, .. } | Expr::Borrow { expr, .. } | Expr::Try(expr) => {
            measure_expr_complexity(ast, *expr, depth, out);
        }
        Expr::Field { base, .. } => measure_expr_complexity(ast, *base, depth, out),
        Expr::StructInit { .. }
        | Expr::PathCall { .. }
        | Expr::Call { .. }
        | Expr::MethodCall { .. } => measure_call_expr_complexity(ast, eid, depth, out),
        Expr::Int(_) | Expr::Float(_) | Expr::Bool(_) | Expr::Str(_) | Expr::Unit | Expr::Var(_) | Expr::Hole => {}
    }
}

fn measure_call_expr_complexity(
    ast: &Ast,
    eid: ExprId,
    depth: usize,
    out: &mut ComplexityMetrics,
) {
    match ast.expr(eid) {
        Expr::StructInit { fields, .. } => {
            for (_, fe, _) in fields {
                measure_expr_complexity(ast, *fe, depth, out);
            }
        }
        Expr::PathCall { args, .. } | Expr::Call { args, .. } => {
            for &a in args {
                measure_expr_complexity(ast, a, depth, out);
            }
        }
        Expr::MethodCall { receiver, args, .. } => {
            measure_expr_complexity(ast, *receiver, depth, out);
            for &a in args {
                measure_expr_complexity(ast, a, depth, out);
            }
        }
        _ => {}
    }
}

fn measure_branch_expr_complexity(
    ast: &Ast,
    eid: ExprId,
    depth: usize,
    out: &mut ComplexityMetrics,
) {
    match ast.expr(eid) {
        Expr::If {
            cond,
            then_blk,
            else_expr,
        } => {
            out.complexity += 1;
            measure_expr_complexity(ast, *cond, depth, out);
            measure_block_complexity(ast, then_blk, depth + 1, out);
            if let Some(el) = else_expr {
                if matches!(ast.expr(*el), Expr::If { .. }) {
                    measure_expr_complexity(ast, *el, depth, out);
                } else {
                    measure_expr_complexity(ast, *el, depth + 1, out);
                }
            }
        }
        Expr::Match { scrutinee, arms } => {
            measure_expr_complexity(ast, *scrutinee, depth, out);
            out.max_nesting = out.max_nesting.max(depth + 1);
            for arm in arms {
                if !matches!(arm.pat, Pattern::Wildcard(_)) {
                    out.complexity += 1;
                }
                measure_expr_complexity(ast, arm.body, depth + 1, out);
            }
        }
        _ => {}
    }
}

pub(super) fn is_pure_constant_expr(ast: &Ast, eid: ExprId) -> bool {
    match ast.expr(eid) {
        Expr::Int(_) | Expr::Float(_) | Expr::Bool(_) | Expr::Str(_) | Expr::Unit => true,
        Expr::Unary { op: UnOp::Neg | UnOp::Not, expr } => {
            is_pure_constant_expr(ast, *expr)
        }
        Expr::Binary { lhs, rhs, .. } => {
            is_pure_constant_expr(ast, *lhs) && is_pure_constant_expr(ast, *rhs)
        }
        _ => false,
    }
}

pub(super) fn exprs_syntactically_equal(ast: &Ast, a: ExprId, b: ExprId) -> bool {
    match (ast.expr(a), ast.expr(b)) {
        (Expr::Int(x), Expr::Int(y)) => x == y,
        (Expr::Float(x), Expr::Float(y)) => x == y,
        (Expr::Bool(x), Expr::Bool(y)) => x == y,
        (Expr::Str(x), Expr::Str(y)) => x == y,
        (Expr::Unit, Expr::Unit) => true,
        (Expr::Var(x), Expr::Var(y)) => x == y,
        (
            Expr::Field { base: b1, field: f1 },
            Expr::Field { base: b2, field: f2 },
        ) => f1 == f2 && exprs_syntactically_equal(ast, *b1, *b2),
        (
            Expr::Unary { op: o1, expr: e1 },
            Expr::Unary { op: o2, expr: e2 },
        ) => o1 == o2 && exprs_syntactically_equal(ast, *e1, *e2),
        (
            Expr::Binary { op: o1, lhs: l1, rhs: r1 },
            Expr::Binary { op: o2, lhs: l2, rhs: r2 },
        ) => {
            o1 == o2
                && exprs_syntactically_equal(ast, *l1, *l2)
                && exprs_syntactically_equal(ast, *r1, *r2)
        }
        _ => false,
    }
}
