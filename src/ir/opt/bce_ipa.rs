// SPDX-License-Identifier: Apache-2.0

use super::bce_facts::{has_len_clobber, FuncFacts, LenOrigin};
use super::bce_range::{DomFacts, RangeCtx};
use super::func_attrs::{
    call_arg_is_readonly, call_returns_lt_arg, call_returns_lt_slice_len, call_writes_mem,
};
use crate::ir::{Inst, IrBinOp, VReg};

pub(super) fn is_immutable(facts: &FuncFacts, v: VReg) -> bool {
    let cnt = facts.def_counts.get(&v).copied().unwrap_or(0);
    if v.0 < facts.param_count { cnt == 0 } else { cnt <= 1 }
}

pub(super) fn decompose_offset(facts: &FuncFacts, insts: &[Inst], mut v: VReg) -> (VReg, i64, usize) {
    let (mut off, mut earliest) = (0i64, usize::MAX);
    for _ in 0..6 {
        if facts.def_counts.get(&v) != Some(&1) || v.0 < facts.param_count { break; }
        let Some(&pos) = facts.def_pos.get(&v) else { break; };
        match insts[pos] {
            Inst::Mov { src, .. } => { v = src; earliest = earliest.min(pos); }
            Inst::BinOp { op: IrBinOp::Add, lhs, rhs, .. } => {
                let Some((b, c)) = facts.consts.get(&rhs).map(|&c| (lhs, c))
                    .or_else(|| facts.consts.get(&lhs).map(|&c| (rhs, c))) else { break; };
                let Some(n) = off.checked_add(c) else { break; };
                v = b; off = n; earliest = earliest.min(pos);
            }
            Inst::BinOp { op: IrBinOp::Sub, lhs, rhs, .. } => {
                let Some(&c) = facts.consts.get(&rhs) else { break; };
                let Some(n) = off.checked_sub(c) else { break; };
                v = lhs; off = n; earliest = earliest.min(pos);
            }
            _ => break,
        }
    }
    (v, off, earliest)
}

pub(super) fn record_call_upper_bounds(ctx: RangeCtx<'_>, pos: usize, df: &mut DomFacts) {
    let Inst::Call { dst: Some(d), func: callee, ref args } = ctx.insts[pos] else { return; };
    if !is_immutable(ctx.facts, d) { return; }
    for (k, &arg) in args.iter().enumerate() {
        if call_returns_lt_arg(callee, k, ctx.summaries) {
            let (rb, ro, _) = decompose_offset(ctx.facts, ctx.insts, arg);
            if is_immutable(ctx.facts, rb) {
                let off = 0i64.saturating_sub(ro);
                let e = df.upper_bounds.entry((d, rb)).or_insert((off, pos));
                if off > e.0 { *e = (off, pos); }
            }
        }
        if call_returns_lt_slice_len(callee, k, ctx.summaries) {
            if let Some(&orig) = ctx.facts.slice_origins.get(&arg) {
                let e = df.slice_upper_bounds.entry((d, orig)).or_insert((0, pos));
                if 0 > e.0 { *e = (0, pos); }
            }
        }
    }
}

pub(super) struct TrapQuery {
    pub base: VReg,
    pub off: i64,
    pub len: VReg,
    pub trap_pos: usize,
}

fn call_preserves_param_len(ctx: RangeCtx<'_>, call_pos: usize, orig: LenOrigin) -> bool {
    let Inst::Call { func: callee, ref args, .. } = ctx.insts[call_pos] else { return false; };
    !call_writes_mem(callee, ctx.summaries)
        || (matches!(orig, LenOrigin::Param(_))
            && args.iter().enumerate().all(|(i, &a)| {
                ctx.facts.slice_origins.get(&a) != Some(&orig)
                    || call_arg_is_readonly(callee, i, ctx.summaries)
            }))
}

pub(super) fn slice_ub_proves_safe(ctx: RangeCtx<'_>, df: &DomFacts, q: TrapQuery) -> bool {
    let Some(&orig) = ctx.facts.len_origins.get(&q.len) else { return false; };
    let Some(&(max_off, call_pos)) = df.slice_upper_bounds.get(&(q.base, orig)) else { return false; };
    if q.off > max_off { return false; }
    let len_def = ctx.facts.def_pos.get(&q.len).copied().unwrap_or(0);
    if len_def > call_pos && call_pos < q.trap_pos {
        !has_len_clobber(ctx.facts, ctx.summaries, ctx.insts, orig, call_pos + 1, q.trap_pos)
    } else if len_def < call_pos && call_pos < q.trap_pos {
        call_preserves_param_len(ctx, call_pos, orig)
            && !has_len_clobber(ctx.facts, ctx.summaries, ctx.insts, orig, len_def + 1, call_pos)
            && !has_len_clobber(ctx.facts, ctx.summaries, ctx.insts, orig, call_pos + 1, q.trap_pos)
    } else {
        !has_len_clobber(ctx.facts, ctx.summaries, ctx.insts, orig, 0, ctx.insts.len())
    }
}
