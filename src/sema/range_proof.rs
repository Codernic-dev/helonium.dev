// SPDX-License-Identifier: Apache-2.0

use std::collections::HashMap;

use crate::ast::{Ast, Block, Expr, ExprId, FnDecl, Stmt};
use crate::intern::{Interner, Sym};
use crate::span::{DiagSeverity, Diagnostic};

use super::contract_summary::{
    apply_ensures_on_result, build_summaries, finalize_requires_elision, verify_callsite_contract,
    FnContractSummary,
};
use super::range_proof_eval::{
    apply_assign, collect_assigned_locals, eval_cond, eval_interval, is_monotone_inc, refine_cond,
    AbsState, Interval,
};
use super::range_proof_rel::{apply_dbm_let, refine_cond_neg, try_elide_dbm_bounds};
use super::rel_domain::{DbmVar, RelDbm};
use super::results::{CheckedFn, CheckedProgram, ProofStats};
use super::scope_types::{CallKind, IntrinsicOp};
use super::types::LocalId;

struct ProofCtx<'a> {
    ast: &'a Ast,
    all_cfs: &'a [CheckedFn],
    summaries: &'a mut [FnContractSummary],
    locals_by_key: HashMap<(Sym, u32, u32), LocalId>,
    stats: &'a mut ProofStats,
    diags: &'a mut Vec<Diagnostic>,
    ret_iv: Option<Interval>,
    ret_dbm: Option<RelDbm>,
}

fn check_call_expr(ctx: &mut ProofCtx<'_>, cf: &mut CheckedFn, st: &AbsState, eid: ExprId, args: &[ExprId]) {
    for &a in args { check_expr_proof(ctx, cf, st, a); }
    if let Some(CallKind::User(fid) | CallKind::UserMethod { func: fid, .. }) = cf.meta(eid).call {
        verify_callsite_contract(ctx.ast, st, cf, ctx.all_cfs, ctx.summaries, fid.0 as usize, eid, args, ctx.stats, ctx.diags);
    }
}

fn check_expr_proof(ctx: &mut ProofCtx<'_>, cf: &mut CheckedFn, st: &AbsState, eid: ExprId) {
    match ctx.ast.expr(eid) {
        Expr::Field { base, .. } | Expr::Borrow { expr: base, .. }
        | Expr::Unary { expr: base, .. } | Expr::Try(base) => check_expr_proof(ctx, cf, st, *base),
        Expr::Binary { lhs, rhs, .. } => { check_expr_proof(ctx, cf, st, *lhs); check_expr_proof(ctx, cf, st, *rhs); }
        Expr::Call { args, .. } | Expr::PathCall { args, .. } => { let ac = args.clone(); check_call_expr(ctx, cf, st, eid, &ac); }
        Expr::StructInit { fields, .. } => { for &(_, fe, _) in fields { check_expr_proof(ctx, cf, st, fe); } }
        Expr::MethodCall { receiver, args, .. } => {
            let (recv, ac) = (*receiver, args.clone());
            check_expr_proof(ctx, cf, st, recv);
            check_call_expr(ctx, cf, st, eid, &ac);
            try_elide_slice_bounds(ctx, cf, st, eid, recv, &ac);
        }
        Expr::Block(b) | Expr::Closure { body: b, .. } => { let mut inner = st.clone(); let _ = check_block_proof(ctx, cf, &mut inner, b); }
        Expr::If { cond, then_blk, else_expr } => {
            check_expr_proof(ctx, cf, st, *cond);
            let mut th_st = st.clone();
            refine_cond(&mut th_st, ctx.ast, cf, *cond);
            let _ = check_block_proof(ctx, cf, &mut th_st, then_blk);
            if let Some(el) = else_expr {
                let mut el_st = st.clone();
                refine_cond_neg(&mut el_st, ctx.ast, cf, *cond);
                check_expr_proof(ctx, cf, &el_st, *el);
            }
        }
        Expr::Match { scrutinee, arms } => {
            check_expr_proof(ctx, cf, st, *scrutinee);
            for arm in arms { check_expr_proof(ctx, cf, st, arm.body); }
        }
        _ => {}
    }
}

fn try_elide_slice_bounds(
    ctx: &mut ProofCtx<'_>, cf: &mut CheckedFn, st: &AbsState, eid: ExprId, recv: ExprId, args: &[ExprId],
) {
    if try_elide_dbm_bounds(st, ctx.ast, cf, eid, recv, args) {
        cf.meta_mut(eid).skip_bounds_check = true;
        ctx.stats.elided_bounds_checks += 1;
        return;
    }
    if !matches!(cf.meta(eid).call, Some(CallKind::Intrinsic { op: IntrinsicOp::SliceGet | IntrinsicOp::SliceSet, .. })) { return; }
    let (Some(s_lid), Some(&idx_e)) = (cf.meta(recv).local, args.first()) else { return };
    let Some(idx_lid) = cf.meta(idx_e).local else { return };
    if st.ivs.get(&idx_lid).is_some_and(|iv| iv.lo >= 0) && st.lt_len.get(&idx_lid) == Some(&s_lid) {
        cf.meta_mut(eid).skip_bounds_check = true;
        ctx.stats.elided_bounds_checks += 1;
    }
}

fn check_while_proof(
    ctx: &mut ProofCtx<'_>, cf: &mut CheckedFn, st: &mut AbsState, cond: ExprId, body: &Block,
) {
    let mutated = collect_assigned_locals(ctx.ast, cf, body);
    let pre = st.clone();
    for lid in &mutated {
        let mono = is_monotone_inc(ctx.ast, cf, body, *lid);
        if let Some(iv) = st.ivs.get(lid).copied() {
            if mono { st.ivs.insert(*lid, Interval { lo: iv.lo, hi: i64::MAX }); } else { st.ivs.remove(lid); }
        }
        st.lt_len.remove(lid);
        st.dbm.forget(DbmVar::Local(*lid));
        if mono {
            if let Some(iv) = pre.ivs.get(lid) { st.dbm.constrain_ge_const(*lid, iv.lo); }
        }
    }
    let mut loop_st = st.clone();
    check_expr_proof(ctx, cf, &loop_st, cond);
    refine_cond(&mut loop_st, ctx.ast, cf, cond);
    let _ = check_block_proof(ctx, cf, &mut loop_st, body);
    *st = pre.clone();
    for lid in mutated {
        if !(is_monotone_inc(ctx.ast, cf, body, lid) && st.ivs.get(&lid).is_some_and(|i| i.lo >= 0)) { st.ivs.remove(&lid); }
        else if let Some(iv) = st.ivs.get(&lid).copied() { st.ivs.insert(lid, Interval { lo: iv.lo, hi: i64::MAX }); }
        st.lt_len.remove(&lid);
    }
    st.dbm = pre.dbm.widen(&loop_st.dbm);
    refine_cond_neg(st, ctx.ast, cf, cond);
}

fn record_ret(ctx: &mut ProofCtx<'_>, cf: &CheckedFn, st: &AbsState, expr: ExprId) -> Interval {
    let iv = eval_interval(st, ctx.ast, cf, expr);
    if matches!(ctx.ast.expr(expr), Expr::If { .. } | Expr::Match { .. } | Expr::Block(_)) {
        return iv;
    }
    ctx.ret_iv = Some(match ctx.ret_iv { Some(p) => p.join(iv), None => iv });
    if let Some(res_lid) = cf.result_local {
        let mut r_st = st.clone();
        apply_dbm_let(&mut r_st, ctx.ast, cf, res_lid, expr);
        ctx.ret_dbm = Some(match &ctx.ret_dbm { Some(prev) => prev.join(&r_st.dbm), None => r_st.dbm });
    }
    iv
}

fn check_block_proof(ctx: &mut ProofCtx<'_>, cf: &mut CheckedFn, st: &mut AbsState, blk: &Block) -> Option<Interval> {
    for &sid in &blk.stmts {
        match ctx.ast.stmt(sid) {
            Stmt::Let { name, name_span, init, .. } => {
                check_expr_proof(ctx, cf, st, *init);
                let iv = eval_interval(st, ctx.ast, cf, *init);
                if let Some(&lid) = ctx.locals_by_key.get(&(*name, name_span.start, name_span.end)) {
                    st.ivs.insert(lid, iv);
                    apply_dbm_let(st, ctx.ast, cf, lid, *init);
                    if let Expr::Call { args, .. } | Expr::MethodCall { args, .. } = ctx.ast.expr(*init) {
                        if let Some(CallKind::User(fid) | CallKind::UserMethod { func: fid, .. }) = cf.meta(*init).call {
                            if let (Some(ens), Some(ccf)) = (ctx.summaries.get(fid.0 as usize).and_then(|s| s.ensures_expr), ctx.all_cfs.get(fid.0 as usize)) {
                                apply_ensures_on_result(st, ctx.ast, cf, ccf, ens, lid, args);
                            }
                        }
                    }
                }
            }
            Stmt::Assign { target, op, value } => { check_expr_proof(ctx, cf, st, *value); apply_assign(ctx.ast, cf, st, *target, *op, *value); }
            Stmt::While { cond, body } => check_while_proof(ctx, cf, st, *cond, body),
            Stmt::Loop { body } => {
                for lid in collect_assigned_locals(ctx.ast, cf, body) { st.ivs.remove(&lid); st.lt_len.remove(&lid); st.dbm.forget(DbmVar::Local(lid)); }
                let mut inner = st.clone(); let _ = check_block_proof(ctx, cf, &mut inner, body);
            }
            Stmt::Return(Some(e)) => { check_expr_proof(ctx, cf, st, *e); let _ = record_ret(ctx, cf, st, *e); }
            Stmt::Expr(e) => check_expr_proof(ctx, cf, st, *e),
            _ => {}
        }
    }
    blk.tail.map(|t| { check_expr_proof(ctx, cf, st, t); record_ret(ctx, cf, st, t) })
}

pub fn run_range_proofs(ast: &Ast, checked: &mut CheckedProgram, interner: &Interner) -> Vec<Diagnostic> {
    let (mut diags, mut stats) = (Vec::new(), ProofStats::default());
    let all_cfs = checked.funcs.clone();
    let mut summaries = build_summaries(ast, interner);
    for (fdecl, cf) in ast.funcs.iter().zip(checked.funcs.iter_mut()) {
        if !fdecl.is_extern_c { run_fn_proof(ast, fdecl, cf, &all_cfs, &mut summaries, &mut stats, &mut diags); }
    }
    finalize_requires_elision(&ast.funcs, &mut checked.funcs, &summaries, &mut stats);
    checked.proof_stats = stats;
    diags
}

fn run_fn_proof(
    ast: &Ast, fdecl: &FnDecl, cf: &mut CheckedFn, all_cfs: &[CheckedFn],
    summaries: &mut [FnContractSummary], stats: &mut ProofStats, diags: &mut Vec<Diagnostic>,
) {
    let mut locals_by_key = HashMap::new();
    for (idx, loc) in cf.locals.iter().enumerate() { locals_by_key.insert((loc.name, loc.span.start, loc.span.end), LocalId(idx as u32)); }
    let mut st = AbsState::default();
    if let Some(req) = fdecl.requires { refine_cond(&mut st, ast, cf, req); }
    let mut ctx = ProofCtx { ast, all_cfs, summaries, locals_by_key, stats, diags, ret_iv: None, ret_dbm: None };
    let _ = check_block_proof(&mut ctx, cf, &mut st, &fdecl.body);
    if let Some(ens) = fdecl.ensures {
        if let (Some(res_lid), Some(riv)) = (cf.result_local, ctx.ret_iv) { st.ivs.insert(res_lid, riv); }
        if let Some(rdbm) = ctx.ret_dbm { st.dbm = rdbm; }
        match eval_cond(&st, ast, cf, ens) {
            Some(true) => { ctx.stats.proven_contracts += 1; ctx.stats.elided_contract_checks += 1; cf.elide_ensures = true; }
            Some(false) => ctx.diags.push(Diagnostic::error("O403", ast.expr_span(ens), "static postcondition `ensures` is provably violated").with_severity(DiagSeverity::Oracle)),
            None => {}
        }
    }
}
