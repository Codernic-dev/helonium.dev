// SPDX-License-Identifier: Apache-2.0

use crate::ast::{AssignOp, Ast, BinOp, Expr, ExprId, UnOp};

use super::range_proof_eval::{eval_interval, flip_op, refine_cond, refine_local_bound, slice_len_local, AbsState, Interval};
use super::rel_domain::DbmVar;
use super::results::CheckedFn;
use super::scope_types::{CallKind, IntrinsicOp};
use super::types::LocalId;

/// Extracts a linear difference term `(DbmVar, offset)` representing `var + offset` (or `Zero + c`).
pub(super) fn expr_to_dbm_term(ast: &Ast, cf: &CheckedFn, eid: ExprId) -> Option<(DbmVar, i64)> {
    match ast.expr(eid) {
        Expr::Int(v) => Some((DbmVar::Zero, *v)),
        Expr::Var(_) => cf.meta(eid).local.map(|l| (DbmVar::Local(l), 0)),
        Expr::MethodCall { .. } => slice_len_local(ast, cf, eid).map(|s| (DbmVar::SliceLen(s), 0)),
        Expr::Binary { op: BinOp::Add, lhs, rhs } => {
            match (expr_to_dbm_term(ast, cf, *lhs), expr_to_dbm_term(ast, cf, *rhs)) {
                (Some((v, o)), Some((DbmVar::Zero, c))) | (Some((DbmVar::Zero, c)), Some((v, o))) => {
                    Some((v, o.saturating_add(c)))
                }
                _ => None,
            }
        }
        Expr::Binary { op: BinOp::Sub, lhs, rhs } => {
            match (expr_to_dbm_term(ast, cf, *lhs), expr_to_dbm_term(ast, cf, *rhs)) {
                (Some((v, o)), Some((DbmVar::Zero, c))) => Some((v, o.saturating_sub(c))),
                _ => None,
            }
        }
        _ => None,
    }
}

pub(super) fn negate_cmp(op: BinOp) -> Option<BinOp> {
    Some(match op {
        BinOp::Lt => BinOp::Ge,
        BinOp::Le => BinOp::Gt,
        BinOp::Gt => BinOp::Le,
        BinOp::Ge => BinOp::Lt,
        BinOp::Eq => BinOp::Ne,
        BinOp::Ne => BinOp::Eq,
        _ => return None,
    })
}

pub(super) fn refine_dbm_cmp(st: &mut AbsState, ast: &Ast, cf: &CheckedFn, op: BinOp, lhs: ExprId, rhs: ExprId) {
    let Some((va, oa)) = expr_to_dbm_term(ast, cf, lhs) else { return };
    let Some((vb, ob)) = expr_to_dbm_term(ast, cf, rhs) else { return };
    match op {
        BinOp::Lt => st.dbm.constrain_diff(va, vb, ob.saturating_sub(oa).saturating_sub(1)),
        BinOp::Le => st.dbm.constrain_diff(va, vb, ob.saturating_sub(oa)),
        BinOp::Gt => st.dbm.constrain_diff(vb, va, oa.saturating_sub(ob).saturating_sub(1)),
        BinOp::Ge => st.dbm.constrain_diff(vb, va, oa.saturating_sub(ob)),
        BinOp::Eq => {
            st.dbm.constrain_diff(va, vb, ob.saturating_sub(oa));
            st.dbm.constrain_diff(vb, va, oa.saturating_sub(ob));
        }
        _ => {}
    }
}

pub(super) fn eval_rel_cmp(st: &AbsState, ast: &Ast, cf: &CheckedFn, op: BinOp, lhs: ExprId, rhs: ExprId) -> Option<bool> {
    let (va, oa) = expr_to_dbm_term(ast, cf, lhs)?;
    let (vb, ob) = expr_to_dbm_term(ast, cf, rhs)?;
    match op {
        BinOp::Lt => st.dbm.prove_diff_le(va, vb, ob.saturating_sub(oa).saturating_sub(1)),
        BinOp::Le => st.dbm.prove_diff_le(va, vb, ob.saturating_sub(oa)),
        BinOp::Gt => st.dbm.prove_diff_le(vb, va, oa.saturating_sub(ob).saturating_sub(1)),
        BinOp::Ge => st.dbm.prove_diff_le(vb, va, oa.saturating_sub(ob)),
        BinOp::Eq => match (
            st.dbm.prove_diff_le(va, vb, ob.saturating_sub(oa)),
            st.dbm.prove_diff_le(vb, va, oa.saturating_sub(ob)),
        ) {
            (Some(true), Some(true)) => Some(true),
            (Some(false), _) | (_, Some(false)) => Some(false),
            _ => None,
        },
        _ => None,
    }
}

/// Models `let lid = init` and `lid op= rhs` in the DBM (including `mid = lo + (hi - lo) / 2`!).
pub(super) fn apply_dbm_let(st: &mut AbsState, ast: &Ast, cf: &CheckedFn, lid: LocalId, init: ExprId) {
    st.dbm.forget(DbmVar::Local(lid));
    if let Some((v, off)) = expr_to_dbm_term(ast, cf, init) {
        if v == DbmVar::Zero {
            st.dbm.constrain_le_const(lid, off);
            st.dbm.constrain_ge_const(lid, off);
        } else {
            st.dbm.constrain_diff(DbmVar::Local(lid), v, off);
            st.dbm.constrain_diff(v, DbmVar::Local(lid), off.saturating_neg());
        }
        return;
    }
    if let Expr::Binary { op: BinOp::Add, lhs, rhs } = ast.expr(init) {
        if let (Some((DbmVar::Local(lo), 0)), Expr::Binary { op: BinOp::Div, lhs: num, rhs: den }) =
            (expr_to_dbm_term(ast, cf, *lhs), ast.expr(*rhs))
        {
            if let (Expr::Binary { op: BinOp::Sub, lhs: hi_e, rhs: lo_e }, Expr::Int(2)) = (ast.expr(*num), ast.expr(*den)) {
                if let (Some((DbmVar::Local(hi), 0)), Some((DbmVar::Local(lo2), 0))) =
                    (expr_to_dbm_term(ast, cf, *hi_e), expr_to_dbm_term(ast, cf, *lo_e))
                {
                    if lo == lo2 && st.dbm.prove_diff_le(DbmVar::Local(lo), DbmVar::Local(hi), 0) == Some(true) {
                        st.dbm.constrain_diff(DbmVar::Local(lo), DbmVar::Local(lid), 0);
                        let hi_off = if st.dbm.prove_diff_le(DbmVar::Local(lo), DbmVar::Local(hi), -1) == Some(true) { -1 } else { 0 };
                        st.dbm.constrain_diff(DbmVar::Local(lid), DbmVar::Local(hi), hi_off);
                    }
                }
            }
        }
    }
    let iv = eval_interval(st, ast, cf, init);
    if iv.lo > Interval::TOP.lo { st.dbm.constrain_ge_const(lid, iv.lo); }
    if iv.hi < Interval::TOP.hi { st.dbm.constrain_le_const(lid, iv.hi); }
}

pub(super) fn apply_dbm_assign(st: &mut AbsState, ast: &Ast, cf: &CheckedFn, lid: LocalId, op: AssignOp, val: ExprId) {
    match op {
        AssignOp::Assign => apply_dbm_let(st, ast, cf, lid, val),
        AssignOp::AddAssign => {
            if let Expr::Int(c) = ast.expr(val) { st.dbm.shift_local(lid, *c); } else { st.dbm.forget(DbmVar::Local(lid)); }
        }
        AssignOp::SubAssign => {
            if let Expr::Int(c) = ast.expr(val) { st.dbm.shift_local(lid, c.saturating_neg()); } else { st.dbm.forget(DbmVar::Local(lid)); }
        }
        _ => st.dbm.forget(DbmVar::Local(lid)),
    }
}

pub(super) fn refine_cond_neg(st: &mut AbsState, ast: &Ast, cf: &CheckedFn, eid: ExprId) {
    match ast.expr(eid) {
        Expr::Unary { op: UnOp::Not, expr } => refine_cond(st, ast, cf, *expr),
        Expr::Binary { op: BinOp::Or, lhs, rhs } => {
            refine_cond_neg(st, ast, cf, *lhs);
            refine_cond_neg(st, ast, cf, *rhs);
        }
        Expr::Binary { op, lhs, rhs } => {
            if let Some(neg) = negate_cmp(*op) {
                refine_dbm_cmp(st, ast, cf, neg, *lhs, *rhs);
                refine_local_bound(st, cf, neg, *lhs, eval_interval(st, ast, cf, *rhs));
                refine_local_bound(st, cf, flip_op(neg), *rhs, eval_interval(st, ast, cf, *lhs));
            }
        }
        _ => {}
    }
}

pub(super) fn try_elide_dbm_bounds(st: &AbsState, ast: &Ast, cf: &CheckedFn, eid: ExprId, recv: ExprId, args: &[ExprId]) -> bool {
    if !matches!(cf.meta(eid).call, Some(CallKind::Intrinsic { op: IntrinsicOp::SliceGet | IntrinsicOp::SliceSet, .. })) {
        return false;
    }
    let Some(s_lid) = cf.meta(recv).local else { return false };
    let Some(&idx_e) = args.first() else { return false };
    let Some((va, oa)) = expr_to_dbm_term(ast, cf, idx_e) else { return false };
    let ge0 = st.dbm.prove_diff_le(DbmVar::Zero, va, oa) == Some(true);
    let lt_len = st.dbm.prove_diff_le(va, DbmVar::SliceLen(s_lid), -1 - oa) == Some(true);
    ge0 && lt_len
}
