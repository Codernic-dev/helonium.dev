// SPDX-License-Identifier: Apache-2.0

use crate::ast::{Ast, Block, Expr, ExprId, Stmt};
use crate::sema::{CallKind, CheckedFn, FuncId, GlobalEnv};

pub(super) fn collect_fn_outgoing_edges(
    ast: &Ast,
    env: &GlobalEnv,
    cf: &CheckedFn,
    blk: &Block,
    out: &mut Vec<FuncId>,
) {
    for &sid in &blk.stmts {
        match ast.stmt(sid) {
            Stmt::Let { init, .. } => collect_expr_outgoing_edges(ast, env, cf, *init, out),
            Stmt::Assign { target, value, .. } => {
                collect_expr_outgoing_edges(ast, env, cf, *target, out);
                collect_expr_outgoing_edges(ast, env, cf, *value, out);
            }
            Stmt::While { cond, body } => {
                collect_expr_outgoing_edges(ast, env, cf, *cond, out);
                collect_fn_outgoing_edges(ast, env, cf, body, out);
            }
            Stmt::Loop { body } => collect_fn_outgoing_edges(ast, env, cf, body, out),
            Stmt::Return(Some(e)) | Stmt::Expr(e) => {
                collect_expr_outgoing_edges(ast, env, cf, *e, out);
            }
            Stmt::Return(None) | Stmt::Break | Stmt::Continue => {}
        }
    }
    if let Some(tail) = blk.tail {
        collect_expr_outgoing_edges(ast, env, cf, tail, out);
    }
}

pub(super) fn collect_expr_outgoing_edges(
    ast: &Ast,
    env: &GlobalEnv,
    cf: &CheckedFn,
    eid: ExprId,
    out: &mut Vec<FuncId>,
) {
    if let Some((port_id, impl_tag)) = cf.meta(eid).port_coerce {
        if let Some(imp) = env.ports[port_id.0 as usize]
            .impls
            .iter()
            .find(|im| im.impl_tag == impl_tag)
        {
            out.extend_from_slice(&imp.method_fids);
        }
    }
    if let Some(ck) = cf.meta(eid).call {
        collect_call_outgoing_edges(ck, env, out);
    }
    collect_composite_outgoing_edges(ast, env, cf, eid, out);
}

fn collect_call_outgoing_edges(ck: CallKind, env: &GlobalEnv, out: &mut Vec<FuncId>) {
    match ck {
        CallKind::User(fid)
        | CallKind::UserMethod { func: fid, .. }
        | CallKind::SpawnTask { target_fn: fid } => {
            out.push(fid);
        }
        CallKind::ExternC { sym_name } => {
            if let Some(&fid) = env.func_by_name.get(&sym_name) {
                out.push(fid);
            }
        }
        CallKind::PortMethod { port_id, method_idx, .. } => {
            for imp in &env.ports[port_id.0 as usize].impls {
                if let Some(&mfid) = imp.method_fids.get(method_idx as usize) {
                    out.push(mfid);
                }
            }
        }
        _ => {}
    }
}

fn collect_composite_outgoing_edges(
    ast: &Ast,
    env: &GlobalEnv,
    cf: &CheckedFn,
    eid: ExprId,
    out: &mut Vec<FuncId>,
) {
    match ast.expr(eid) {
        Expr::Unary { expr, .. } | Expr::Borrow { expr, .. } | Expr::Try(expr) => {
            collect_expr_outgoing_edges(ast, env, cf, *expr, out);
        }
        Expr::Field { base, .. } => collect_expr_outgoing_edges(ast, env, cf, *base, out),
        Expr::Binary { lhs, rhs, .. } => {
            collect_expr_outgoing_edges(ast, env, cf, *lhs, out);
            collect_expr_outgoing_edges(ast, env, cf, *rhs, out);
        }
        Expr::StructInit { .. }
        | Expr::PathCall { .. }
        | Expr::Call { .. }
        | Expr::MethodCall { .. } => collect_call_args_outgoing_edges(ast, env, cf, eid, out),
        Expr::Block(blk) | Expr::Closure { body: blk, .. } => collect_fn_outgoing_edges(ast, env, cf, blk, out),
        Expr::If { cond, then_blk, else_expr } => {
            collect_expr_outgoing_edges(ast, env, cf, *cond, out);
            collect_fn_outgoing_edges(ast, env, cf, then_blk, out);
            if let Some(el) = else_expr {
                collect_expr_outgoing_edges(ast, env, cf, *el, out);
            }
        }
        Expr::Match { scrutinee, arms } => {
            collect_expr_outgoing_edges(ast, env, cf, *scrutinee, out);
            for arm in arms {
                collect_expr_outgoing_edges(ast, env, cf, arm.body, out);
            }
        }
        Expr::Int(_) | Expr::Float(_) | Expr::Bool(_) | Expr::Str(_) | Expr::Unit | Expr::Var(_) | Expr::Hole => {}
    }
}

fn collect_call_args_outgoing_edges(
    ast: &Ast,
    env: &GlobalEnv,
    cf: &CheckedFn,
    eid: ExprId,
    out: &mut Vec<FuncId>,
) {
    match ast.expr(eid) {
        Expr::StructInit { fields, .. } => {
            for (_, fe, _) in fields {
                collect_expr_outgoing_edges(ast, env, cf, *fe, out);
            }
        }
        Expr::PathCall { args, .. } | Expr::Call { args, .. } => {
            for &a in args {
                collect_expr_outgoing_edges(ast, env, cf, a, out);
            }
        }
        Expr::MethodCall { receiver, args, .. } => {
            collect_expr_outgoing_edges(ast, env, cf, *receiver, out);
            for &a in args {
                collect_expr_outgoing_edges(ast, env, cf, a, out);
            }
        }
        _ => {}
    }
}
