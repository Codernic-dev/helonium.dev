// SPDX-License-Identifier: Apache-2.0

use crate::ast::{Ast, BinOp, Expr, ExprId, FnDecl, UnOp};
use crate::intern::Interner;
use crate::span::{DiagSeverity, Diagnostic};

use super::range_proof_eval::{cmp_intervals, eval_interval, AbsState, Interval};
use super::rel_domain::DbmVar;
use super::results::{CheckedFn, ProofStats};
use super::types::LocalId;

#[derive(Clone, Debug)]
pub struct FnContractSummary {
    pub is_internal: bool,
    pub requires_expr: Option<ExprId>,
    pub ensures_expr: Option<ExprId>,
    pub all_callsites_proven: bool,
    pub callsite_count: usize,
}

pub fn build_summaries(ast: &Ast, interner: &Interner) -> Vec<FnContractSummary> {
    ast.funcs.iter().map(|f| {
        let is_internal = !f.is_pub && !f.is_export && f.impl_port.is_none() && f.name != interner.kw.fn_main;
        FnContractSummary {
            is_internal,
            requires_expr: f.requires,
            ensures_expr: f.ensures,
            all_callsites_proven: is_internal && f.requires.is_some(),
            callsite_count: 0,
        }
    }).collect()
}

fn eval_callee_term(
    caller_st: &AbsState, ast: &Ast, caller_cf: &CheckedFn, callee_cf: &CheckedFn,
    eid: ExprId, args: &[ExprId],
) -> (Interval, Option<(DbmVar, i64)>) {
    match ast.expr(eid) {
        Expr::Int(v) => (Interval::exact(*v), Some((DbmVar::Zero, *v))),
        Expr::Var(_) => {
            if let Some(LocalId(idx)) = callee_cf.meta(eid).local {
                if let Some(&arg_e) = args.get(idx as usize) {
                    let iv = eval_interval(caller_st, ast, caller_cf, arg_e);
                    let dbm_ref = caller_cf.meta(arg_e).local.map(|l| (DbmVar::Local(l), 0));
                    return (iv, dbm_ref);
                }
            }
            (Interval::TOP, None)
        }
        Expr::Unary { op: UnOp::Neg, expr } => {
            let (i, _) = eval_callee_term(caller_st, ast, caller_cf, callee_cf, *expr, args);
            (Interval { lo: i.hi.saturating_neg(), hi: i.lo.saturating_neg() }, None)
        }
        Expr::Binary { op: BinOp::Add, lhs, rhs } => {
            let (li, ld) = eval_callee_term(caller_st, ast, caller_cf, callee_cf, *lhs, args);
            let (ri, rd) = eval_callee_term(caller_st, ast, caller_cf, callee_cf, *rhs, args);
            let d = match (ld, rd) {
                (Some((v, o1)), Some((DbmVar::Zero, o2))) => Some((v, o1.saturating_add(o2))),
                (Some((DbmVar::Zero, o1)), Some((v, o2))) => Some((v, o1.saturating_add(o2))),
                _ => None,
            };
            (li.add(ri), d)
        }
        _ => (Interval::TOP, None),
    }
}

fn eval_callee_cmp(
    caller_st: &AbsState, ast: &Ast, caller_cf: &CheckedFn, callee_cf: &CheckedFn,
    op: BinOp, lhs: ExprId, rhs: ExprId, args: &[ExprId],
) -> Option<bool> {
    let (li, ld) = eval_callee_term(caller_st, ast, caller_cf, callee_cf, lhs, args);
    let (ri, rd) = eval_callee_term(caller_st, ast, caller_cf, callee_cf, rhs, args);
    if let (Some((va, oa)), Some((vb, ob))) = (ld, rd) {
        let dbm_res = match op {
            BinOp::Lt => caller_st.dbm.prove_diff_le(va, vb, ob.saturating_sub(oa).saturating_sub(1)),
            BinOp::Le => caller_st.dbm.prove_diff_le(va, vb, ob.saturating_sub(oa)),
            BinOp::Gt => caller_st.dbm.prove_diff_le(vb, va, oa.saturating_sub(ob).saturating_sub(1)),
            BinOp::Ge => caller_st.dbm.prove_diff_le(vb, va, oa.saturating_sub(ob)),
            _ => None,
        };
        if dbm_res.is_some() { return dbm_res; }
    }
    cmp_intervals(op, li, ri)
}

pub fn eval_callee_cond(
    caller_st: &AbsState, ast: &Ast, caller_cf: &CheckedFn, callee_cf: &CheckedFn,
    eid: ExprId, args: &[ExprId],
) -> Option<bool> {
    match ast.expr(eid) {
        Expr::Bool(b) => Some(*b),
        Expr::Unary { op: UnOp::Not, expr } => eval_callee_cond(caller_st, ast, caller_cf, callee_cf, *expr, args).map(|b| !b),
        Expr::Binary { op: BinOp::And, lhs, rhs } => {
            match (eval_callee_cond(caller_st, ast, caller_cf, callee_cf, *lhs, args),
                   eval_callee_cond(caller_st, ast, caller_cf, callee_cf, *rhs, args)) {
                (Some(true), Some(true)) => Some(true),
                (Some(false), _) | (_, Some(false)) => Some(false),
                _ => None,
            }
        }
        Expr::Binary { op: BinOp::Or, lhs, rhs } => {
            match (eval_callee_cond(caller_st, ast, caller_cf, callee_cf, *lhs, args),
                   eval_callee_cond(caller_st, ast, caller_cf, callee_cf, *rhs, args)) {
                (Some(true), _) | (_, Some(true)) => Some(true),
                (Some(false), Some(false)) => Some(false),
                _ => None,
            }
        }
        Expr::Binary { op, lhs, rhs } => eval_callee_cmp(caller_st, ast, caller_cf, callee_cf, *op, *lhs, *rhs, args),
        _ => None,
    }
}

pub fn verify_callsite_contract(
    ast: &Ast, caller_st: &AbsState, caller_cf: &CheckedFn, all_cfs: &[CheckedFn],
    summaries: &mut [FnContractSummary], fid: usize, call_eid: ExprId, args: &[ExprId],
    stats: &mut ProofStats, diags: &mut Vec<Diagnostic>,
) {
    let Some(sum) = summaries.get_mut(fid) else { return };
    sum.callsite_count += 1;
    let Some(req) = sum.requires_expr else { return };
    let Some(callee_cf) = all_cfs.get(fid) else { sum.all_callsites_proven = false; return; };
    match eval_callee_cond(caller_st, ast, caller_cf, callee_cf, req, args) {
        Some(true) => stats.proven_preconditions += 1,
        Some(false) => {
            sum.all_callsites_proven = false;
            diags.push(
                Diagnostic::error("O403", ast.expr_span(call_eid), "static precondition `requires` is provably violated at call site")
                    .with_severity(DiagSeverity::Oracle),
            );
        }
        None => sum.all_callsites_proven = false,
    }
}

pub fn apply_ensures_on_result(
    st: &mut AbsState, ast: &Ast, caller_cf: &CheckedFn, callee_cf: &CheckedFn,
    ens: ExprId, dst: LocalId, args: &[ExprId],
) {
    let Expr::Binary { op, lhs, rhs } = ast.expr(ens) else { return };
    if *op == BinOp::And {
        apply_ensures_on_result(st, ast, caller_cf, callee_cf, *lhs, dst, args);
        apply_ensures_on_result(st, ast, caller_cf, callee_cf, *rhs, dst, args);
        return;
    }
    let map_side = |e: ExprId| -> Option<(DbmVar, i64)> {
        if callee_cf.result_local.is_some() && callee_cf.meta(e).local == callee_cf.result_local {
            return Some((DbmVar::Local(dst), 0));
        }
        let (_, d) = eval_callee_term(st, ast, caller_cf, callee_cf, e, args);
        d
    };
    if let (Some((va, oa)), Some((vb, ob))) = (map_side(*lhs), map_side(*rhs)) {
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
}

pub fn finalize_requires_elision(
    funcs: &[FnDecl], cfs: &mut [CheckedFn], summaries: &[FnContractSummary], stats: &mut ProofStats,
) {
    for ((fdecl, cf), sum) in funcs.iter().zip(cfs.iter_mut()).zip(summaries.iter()) {
        if fdecl.requires.is_some() && sum.is_internal && sum.callsite_count > 0 && sum.all_callsites_proven {
            cf.elide_requires = true;
            stats.elided_contract_checks += 1;
        }
    }
}
