// SPDX-License-Identifier: Apache-2.0

use crate::ast::{AssignOp, Ast, Block, Expr, ExprId, MatchArm, Stmt, StmtId};
use crate::intern::Interner;

use super::fmt_expr::{fmt_expr, fmt_pattern, fmt_type};

pub fn fmt_assign_op(op: AssignOp) -> &'static str {
    match op {
        AssignOp::Assign => "=", AssignOp::AddAssign => "+=",
        AssignOp::SubAssign => "-=", AssignOp::MulAssign => "*=",
        AssignOp::DivAssign => "/=",
    }
}

pub fn fmt_block(blk: &Block, indent: usize, ast: &Ast, interner: &Interner) -> String {
    let mut out = String::new();
    let pad = " ".repeat(indent);
    for &sid in &blk.stmts {
        out.push_str(&pad);
        out.push_str(&fmt_stmt(sid, indent, ast, interner));
        out.push('\n');
    }
    if let Some(tail) = blk.tail {
        out.push_str(&pad);
        out.push_str(&fmt_expr_or_block(tail, indent, ast, interner));
        out.push('\n');
    }
    out
}

pub fn fmt_if_expr(
    cond: ExprId,
    then_blk: &Block,
    else_expr: Option<ExprId>,
    indent: usize,
    ast: &Ast,
    interner: &Interner,
) -> String {
    let mut out = format!("if {}", fmt_expr(cond, ast, interner));
    out.push_str(" {\n");
    out.push_str(&fmt_block(then_blk, indent + 4, ast, interner));
    out.push_str(&" ".repeat(indent));
    if let Some(el) = else_expr {
        out.push_str("} else ");
        out.push_str(&fmt_expr_or_block(el, indent, ast, interner));
    } else {
        out.push('}');
    }
    out
}

pub fn fmt_match_expr(
    scrutinee: ExprId,
    arms: &[MatchArm],
    indent: usize,
    ast: &Ast,
    interner: &Interner,
) -> String {
    let pad = " ".repeat(indent);
    let arm_pad = " ".repeat(indent + 4);
    let mut out = format!("match {}", fmt_expr(scrutinee, ast, interner));
    out.push_str(" {\n");
    for arm in arms {
        out.push_str(&arm_pad);
        out.push_str(&format!("{} => ", fmt_pattern(&arm.pat, interner)));
        out.push_str(&fmt_expr_or_block(arm.body, indent + 4, ast, interner));
        out.push_str(",\n");
    }
    out.push_str(&pad);
    out.push('}');
    out
}

pub fn fmt_expr_or_block(id: ExprId, indent: usize, ast: &Ast, interner: &Interner) -> String {
    match ast.expr(id) {
        Expr::Block(blk) => {
            let mut out = "{\n".to_string();
            out.push_str(&fmt_block(blk, indent + 4, ast, interner));
            out.push_str(&" ".repeat(indent));
            out.push('}');
            out
        }
        Expr::If { cond, then_blk, else_expr } => {
            fmt_if_expr(*cond, then_blk, *else_expr, indent, ast, interner)
        }
        Expr::Match { scrutinee, arms } => {
            fmt_match_expr(*scrutinee, arms, indent, ast, interner)
        }
        Expr::Closure { is_move, params, ret_ty, body } => {
            let mv = if *is_move { "move " } else { "" };
            let ps = params.iter().map(|p| {
                let mut_s = if p.mutable { "mut " } else { "" };
                let n = interner.resolve(p.name);
                match p.ty { Some(t) => format!("{mut_s}{n}: {}", fmt_type(t, ast, interner)), None => format!("{mut_s}{n}") }
            }).collect::<Vec<_>>().join(", ");
            let rt = ret_ty.map(|r| format!(" -> {}", fmt_type(r, ast, interner))).unwrap_or_default();
            if body.stmts.is_empty() {
                let t = body.tail.map(|e| fmt_expr(e, ast, interner)).unwrap_or_else(|| "()".into());
                format!("{mv}|{ps}|{rt} {t}")
            } else {
                format!("{mv}|{ps}|{rt} {{\n{}{}}}", fmt_block(body, indent + 4, ast, interner), " ".repeat(indent))
            }
        }
        _ => fmt_expr(id, ast, interner),
    }
}

pub fn fmt_loop_stmt(cond: Option<ExprId>, body: &Block, indent: usize, ast: &Ast, interner: &Interner) -> String {
    let pad = " ".repeat(indent);
    let mut out = match cond {
        Some(c) => format!("while {}", fmt_expr(c, ast, interner)),
        None => "loop".to_string(),
    };
    out.push_str(" {\n");
    out.push_str(&fmt_block(body, indent + 4, ast, interner));
    out.push_str(&pad);
    out.push('}');
    out
}

pub fn fmt_stmt(id: StmtId, indent: usize, ast: &Ast, interner: &Interner) -> String {
    match ast.stmt(id) {
        Stmt::Let { name, mutable, ty, init, .. } => {
            let m = if *mutable { "mut " } else { "" };
            let t = ty.map(|t_id| format!(": {}", fmt_type(t_id, ast, interner))).unwrap_or_default();
            format!("let {}{}{} = {};", m, interner.resolve(*name), t, fmt_expr_or_block(*init, indent, ast, interner))
        }
        Stmt::Assign { target, op, value } => {
            format!("{} {} {};", fmt_expr(*target, ast, interner), fmt_assign_op(*op), fmt_expr(*value, ast, interner))
        }
        Stmt::While { cond, body } => fmt_loop_stmt(Some(*cond), body, indent, ast, interner),
        Stmt::Loop { body } => fmt_loop_stmt(None, body, indent, ast, interner),
        Stmt::Break => "break;".to_string(),
        Stmt::Continue => "continue;".to_string(),
        Stmt::Return(opt) => {
            if let Some(e) = opt { format!("return {};", fmt_expr(*e, ast, interner)) } else { "return;".to_string() }
        }
        Stmt::Expr(e) => {
            let s = fmt_expr_or_block(*e, indent, ast, interner);
            if s.ends_with('}') { s } else { format!("{s};") }
        }
    }
}
