// SPDX-License-Identifier: Apache-2.0

use std::collections::HashMap;

use crate::ast::{AssignOp, Ast, BinOp, Block, Expr, ExprId, Stmt, UnOp};
use super::range_proof_rel::{apply_dbm_assign, eval_rel_cmp, refine_dbm_cmp};
use super::rel_domain::RelDbm;
use super::results::CheckedFn;
use super::scope_types::{CallKind, IntrinsicOp};
use super::types::LocalId;

#[derive(Copy, Clone, Debug, PartialEq, Eq)]
pub(super) struct Interval {
    pub lo: i64,
    pub hi: i64,
}

impl Interval {
    pub(super) const TOP: Self = Self { lo: i64::MIN, hi: i64::MAX };
    pub(super) fn exact(v: i64) -> Self { Self { lo: v, hi: v } }
    pub(super) fn join(self, o: Self) -> Self { Self { lo: self.lo.min(o.lo), hi: self.hi.max(o.hi) } }
    pub(super) fn add(self, o: Self) -> Self {
        Self { lo: self.lo.saturating_add(o.lo), hi: self.hi.saturating_add(o.hi) }
    }
    pub(super) fn sub(self, o: Self) -> Self {
        Self { lo: self.lo.saturating_sub(o.hi), hi: self.hi.saturating_sub(o.lo) }
    }
    pub(super) fn mul(self, o: Self) -> Self {
        let cs = [self.lo.saturating_mul(o.lo), self.lo.saturating_mul(o.hi),
                  self.hi.saturating_mul(o.lo), self.hi.saturating_mul(o.hi)];
        Self { lo: *cs.iter().min().unwrap_or(&i64::MIN), hi: *cs.iter().max().unwrap_or(&i64::MAX) }
    }
}

#[derive(Clone, Default)]
pub(super) struct AbsState {
    pub ivs: HashMap<LocalId, Interval>,
    pub lt_len: HashMap<LocalId, LocalId>,
    pub dbm: RelDbm,
}

pub(super) fn eval_interval(st: &AbsState, ast: &Ast, cf: &CheckedFn, eid: ExprId) -> Interval {
    match ast.expr(eid) {
        Expr::Int(v) => Interval::exact(*v),
        Expr::Var(_) => cf.meta(eid).local.and_then(|l| st.ivs.get(&l).copied()).unwrap_or(Interval::TOP),
        Expr::Unary { op: UnOp::Neg, expr } => {
            let i = eval_interval(st, ast, cf, *expr);
            Interval { lo: i.hi.saturating_neg(), hi: i.lo.saturating_neg() }
        }
        Expr::Binary { op: BinOp::Add, lhs, rhs } => eval_interval(st, ast, cf, *lhs).add(eval_interval(st, ast, cf, *rhs)),
        Expr::Binary { op: BinOp::Sub, lhs, rhs } => eval_interval(st, ast, cf, *lhs).sub(eval_interval(st, ast, cf, *rhs)),
        Expr::Binary { op: BinOp::Mul, lhs, rhs } => eval_interval(st, ast, cf, *lhs).mul(eval_interval(st, ast, cf, *rhs)),
        Expr::MethodCall { .. } if matches!(cf.meta(eid).call, Some(CallKind::Intrinsic { op: IntrinsicOp::SliceLen, .. })) => {
            Interval { lo: 0, hi: i64::MAX }
        }
        Expr::Block(b) => b.tail.map(|t| eval_interval(st, ast, cf, t)).unwrap_or(Interval::TOP),
        _ => Interval::TOP,
    }
}

pub(super) fn eval_cond(st: &AbsState, ast: &Ast, cf: &CheckedFn, eid: ExprId) -> Option<bool> {
    match ast.expr(eid) {
        Expr::Bool(b) => Some(*b),
        Expr::Unary { op: UnOp::Not, expr } => eval_cond(st, ast, cf, *expr).map(|b| !b),
        Expr::Binary { op: BinOp::And, lhs, rhs } => match (eval_cond(st, ast, cf, *lhs), eval_cond(st, ast, cf, *rhs)) {
            (Some(true), Some(true)) => Some(true),
            (Some(false), _) | (_, Some(false)) => Some(false),
            _ => None,
        },
        Expr::Binary { op: BinOp::Or, lhs, rhs } => match (eval_cond(st, ast, cf, *lhs), eval_cond(st, ast, cf, *rhs)) {
            (Some(true), _) | (_, Some(true)) => Some(true),
            (Some(false), Some(false)) => Some(false),
            _ => None,
        },
        Expr::Binary { op, lhs, rhs } => {
            if let Some(r) = eval_rel_cmp(st, ast, cf, *op, *lhs, *rhs) {
                return Some(r);
            }
            let (a, b) = (eval_interval(st, ast, cf, *lhs), eval_interval(st, ast, cf, *rhs));
            cmp_intervals(*op, a, b)
        }
        _ => None,
    }
}

pub(super) fn cmp_intervals(op: BinOp, a: Interval, b: Interval) -> Option<bool> {
    match op {
        BinOp::Lt => if a.hi < b.lo { Some(true) } else if a.lo >= b.hi { Some(false) } else { None },
        BinOp::Le => if a.hi <= b.lo { Some(true) } else if a.lo > b.hi { Some(false) } else { None },
        BinOp::Gt => if a.lo > b.hi { Some(true) } else if a.hi <= b.lo { Some(false) } else { None },
        BinOp::Ge => if a.lo >= b.hi { Some(true) } else if a.hi < b.lo { Some(false) } else { None },
        BinOp::Eq => if a.lo == a.hi && b.lo == b.hi && a.lo == b.lo { Some(true) }
                     else if a.hi < b.lo || b.hi < a.lo { Some(false) } else { None },
        BinOp::Ne => if a.hi < b.lo || b.hi < a.lo { Some(true) }
                     else if a.lo == a.hi && b.lo == b.hi && a.lo == b.lo { Some(false) } else { None },
        _ => None,
    }
}

pub(super) fn slice_len_local(ast: &Ast, cf: &CheckedFn, eid: ExprId) -> Option<LocalId> {
    if let Expr::MethodCall { receiver, .. } = ast.expr(eid) {
        if matches!(cf.meta(eid).call, Some(CallKind::Intrinsic { op: IntrinsicOp::SliceLen, .. })) {
            return cf.meta(*receiver).local;
        }
    }
    None
}

pub(super) fn refine_cond(st: &mut AbsState, ast: &Ast, cf: &CheckedFn, eid: ExprId) {
    let Expr::Binary { op, lhs, rhs } = ast.expr(eid) else { return };
    if *op == BinOp::And {
        refine_cond(st, ast, cf, *lhs);
        refine_cond(st, ast, cf, *rhs);
        return;
    }
    if *op == BinOp::Lt {
        if let (Some(idx), Some(s)) = (cf.meta(*lhs).local, slice_len_local(ast, cf, *rhs)) { st.lt_len.insert(idx, s); }
    } else if *op == BinOp::Gt {
        if let (Some(s), Some(idx)) = (slice_len_local(ast, cf, *lhs), cf.meta(*rhs).local) { st.lt_len.insert(idx, s); }
    }
    refine_dbm_cmp(st, ast, cf, *op, *lhs, *rhs);
    refine_local_bound(st, cf, *op, *lhs, eval_interval(st, ast, cf, *rhs));
    refine_local_bound(st, cf, flip_op(*op), *rhs, eval_interval(st, ast, cf, *lhs));
}

pub(super) fn collect_assigned_locals(ast: &Ast, cf: &CheckedFn, blk: &Block) -> Vec<LocalId> {
    let mut out = Vec::new();
    for &sid in &blk.stmts {
        match ast.stmt(sid) {
            Stmt::Assign { target, .. } => if let Some(l) = cf.meta(*target).local { out.push(l); },
            Stmt::While { body, .. } | Stmt::Loop { body } => out.extend(collect_assigned_locals(ast, cf, body)),
            _ => {}
        }
    }
    out
}

fn is_nonneg_add_to_local(ast: &Ast, cf: &CheckedFn, target_lid: LocalId, expr: ExprId) -> bool {
    let Expr::Binary { op: BinOp::Add, lhs, rhs } = ast.expr(expr) else { return false };
    let is_t = |e: ExprId| cf.meta(e).local == Some(target_lid);
    let is_c = |e: ExprId| matches!(ast.expr(e), Expr::Int(c) if *c >= 0);
    (is_t(*lhs) && is_c(*rhs)) || (is_c(*lhs) && is_t(*rhs))
}

pub(super) fn is_monotone_inc(ast: &Ast, cf: &CheckedFn, blk: &Block, target_lid: LocalId) -> bool {
    let mut found_inc = false;
    for &sid in &blk.stmts {
        if let Stmt::Assign { target, op, value } = ast.stmt(sid) {
            if cf.meta(*target).local == Some(target_lid) {
                match (op, ast.expr(*value)) {
                    (AssignOp::AddAssign, Expr::Int(c)) if *c >= 0 => found_inc = true,
                    (AssignOp::Assign, _) if is_nonneg_add_to_local(ast, cf, target_lid, *value) => found_inc = true,
                    _ => return false,
                }
            }
        }
    }
    found_inc
}

pub(super) fn apply_assign(
    ast: &Ast, cf: &CheckedFn, st: &mut AbsState, target: ExprId, op: AssignOp, val: ExprId,
) {
    let Some(lid) = cf.meta(target).local else { return };
    let rhs_iv = eval_interval(st, ast, cf, val);
    let cur = st.ivs.get(&lid).copied().unwrap_or(Interval::TOP);
    let next = match op {
        AssignOp::Assign => rhs_iv,
        AssignOp::AddAssign => cur.add(rhs_iv),
        AssignOp::SubAssign => cur.sub(rhs_iv),
        AssignOp::MulAssign => cur.mul(rhs_iv),
        AssignOp::DivAssign => Interval::TOP,
    };
    st.ivs.insert(lid, next);
    st.lt_len.remove(&lid);
    apply_dbm_assign(st, ast, cf, lid, op, val);
}

pub(super) fn flip_op(op: BinOp) -> BinOp {
    match op {
        BinOp::Lt => BinOp::Gt, BinOp::Le => BinOp::Ge,
        BinOp::Gt => BinOp::Lt, BinOp::Ge => BinOp::Le,
        other => other,
    }
}

pub(super) fn refine_local_bound(st: &mut AbsState, cf: &CheckedFn, op: BinOp, expr: ExprId, bound: Interval) {
    let Some(lid) = cf.meta(expr).local else { return };
    let cur = st.ivs.get(&lid).copied().unwrap_or(Interval::TOP);
    let next = match op {
        BinOp::Ge => Interval { lo: cur.lo.max(bound.lo), hi: cur.hi },
        BinOp::Gt => Interval { lo: cur.lo.max(bound.lo.saturating_add(1)), hi: cur.hi },
        BinOp::Le => Interval { lo: cur.lo, hi: cur.hi.min(bound.hi) },
        BinOp::Lt => Interval { lo: cur.lo, hi: cur.hi.min(bound.hi.saturating_sub(1)) },
        BinOp::Eq => Interval { lo: cur.lo.max(bound.lo), hi: cur.hi.min(bound.hi) },
        _ => return,
    };
    st.ivs.insert(lid, next);
}
