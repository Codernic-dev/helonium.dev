// SPDX-License-Identifier: Apache-2.0

use super::bce_facts::{same_len, FuncFacts, LenOrigin};
use super::bce_ipa::{decompose_offset, is_immutable, record_call_upper_bounds, slice_ub_proves_safe, TrapQuery};
use super::cfg::BasicBlock;
use super::dom::DomTree;
use super::fast_hash::FastMap;
use super::func_attrs::FuncSummaries;
use crate::ir::{Inst, IrBinOp, IrUnOp, VReg};

#[derive(Clone, Default)]
pub(super) struct DomFacts {
    pub lower_bounds: FastMap<VReg, i64>,
    pub upper_bounds: FastMap<(VReg, VReg), (i64, usize)>,
    pub slice_upper_bounds: FastMap<(VReg, LenOrigin), (i64, usize)>,
}

fn is_bool_cmp(facts: &FuncFacts, insts: &[Inst], v: VReg) -> bool {
    if facts.def_counts.get(&v) != Some(&1) || v.0 < facts.param_count { return false; }
    let Some(&pos) = facts.def_pos.get(&v) else { return false; };
    matches!(
        insts[pos],
        Inst::BinOp { op: IrBinOp::Lt | IrBinOp::Le | IrBinOp::Gt | IrBinOp::Ge | IrBinOp::Eq | IrBinOp::Ne, .. }
    )
}

#[derive(Clone, Copy)]
pub(super) struct RangeCtx<'a> {
    pub facts: &'a FuncFacts,
    pub summaries: &'a FuncSummaries,
    pub insts: &'a [Inst],
}

fn record_cmp(
    ctx: RangeCtx<'_>, df: &mut DomFacts, op: IrBinOp, lhs: VReg, rhs: VReg, guard_pos: usize,
) {
    let (facts, insts) = (ctx.facts, ctx.insts);
    let (op, lhs, rhs) = match op {
        IrBinOp::Gt => (IrBinOp::Lt, rhs, lhs),
        IrBinOp::Ge => (IrBinOp::Le, rhs, lhs),
        _ => (op, lhs, rhs),
    };
    let (lb, lo, _) = decompose_offset(facts, insts, lhs);
    let (rb, ro, _) = decompose_offset(facts, insts, rhs);
    let strict_adj = if op == IrBinOp::Le { 0 } else { 1 };
    if let Some(&c) = facts.consts.get(&lb) {
        if let Some(b) = c.checked_add(lo).and_then(|x| x.checked_sub(ro)).and_then(|x| x.checked_add(strict_adj)) {
            if is_immutable(facts, rb) {
                let e = df.lower_bounds.entry(rb).or_insert(b);
                if b > *e { *e = b; }
            }
        }
        return;
    }
    if is_immutable(facts, lb) && is_immutable(facts, rb) {
        let off = lo.saturating_sub(ro).saturating_sub(if op == IrBinOp::Le { 1 } else { 0 });
        let e = df.upper_bounds.entry((lb, rb)).or_insert((off, guard_pos));
        if off > e.0 { *e = (off, guard_pos); }
    }
}

fn apply_cond(
    ctx: RangeCtx<'_>, df: &mut DomFacts, cond: VReg, truth: bool, guard_pos: usize, depth: u8,
) {
    let (facts, insts) = (ctx.facts, ctx.insts);
    if depth > 4 || facts.def_counts.get(&cond) != Some(&1) || cond.0 < facts.param_count { return; }
    let Some(&pos) = facts.def_pos.get(&cond) else { return; };
    match insts[pos] {
        Inst::BinOp { op: op @ (IrBinOp::Lt | IrBinOp::Le | IrBinOp::Gt | IrBinOp::Ge), lhs, rhs, .. } => {
            let eff = if truth { op } else {
                match op {
                    IrBinOp::Lt => IrBinOp::Ge, IrBinOp::Le => IrBinOp::Gt,
                    IrBinOp::Gt => IrBinOp::Le, _ => IrBinOp::Lt,
                }
            };
            record_cmp(ctx, df, eff, lhs, rhs, guard_pos);
        }
        Inst::BinOp { op: IrBinOp::Mul, lhs, rhs, .. } if truth => {
            apply_cond(ctx, df, lhs, true, guard_pos, depth + 1);
            apply_cond(ctx, df, rhs, true, guard_pos, depth + 1);
        }
        Inst::BinOp { op: IrBinOp::Add, lhs, rhs, .. }
            if !truth && is_bool_cmp(facts, insts, lhs) && is_bool_cmp(facts, insts, rhs) =>
        {
            apply_cond(ctx, df, lhs, false, guard_pos, depth + 1);
            apply_cond(ctx, df, rhs, false, guard_pos, depth + 1);
        }
        Inst::UnOp { op: IrUnOp::Not, src, .. } => {
            apply_cond(ctx, df, src, !truth, guard_pos, depth + 1);
        }
        Inst::BinOp { op: IrBinOp::Eq, lhs, rhs, .. } if truth => {
            if facts.consts.get(&rhs) == Some(&0) { apply_cond(ctx, df, lhs, false, guard_pos, depth + 1); }
            else if facts.consts.get(&lhs) == Some(&0) { apply_cond(ctx, df, rhs, false, guard_pos, depth + 1); }
        }
        _ => {}
    }
}

fn walk_dom(
    b: usize, mut cur: DomFacts, ctx: RangeCtx<'_>, blocks: &[BasicBlock], dom: &DomTree,
    out: &mut [DomFacts],
) {
    if blocks[b].end == 0 || dom.children[b].is_empty() {
        out[b] = cur;
        return;
    }
    out[b] = cur.clone();
    for p in blocks[b].start..blocks[b].end {
        record_call_upper_bounds(ctx, p, &mut cur);
    }
    let term_pos = blocks[b].end - 1;
    let branch = match ctx.insts[term_pos] {
        Inst::Branch { cond, then_lbl, else_lbl } if then_lbl != else_lbl => Some((cond, then_lbl, else_lbl)),
        _ => None,
    };
    let last_idx = dom.children[b].len() - 1;
    for (ci, &c) in dom.children[b].iter().enumerate() {
        let mut next = if ci == last_idx { std::mem::take(&mut cur) } else { cur.clone() };
        if let Some((cond, then_lbl, else_lbl)) = branch {
            if blocks[c].preds.len() == 1 {
                if matches!(ctx.insts[blocks[c].start], Inst::Label(l) if l == then_lbl) {
                    apply_cond(ctx, &mut next, cond, true, term_pos, 0);
                } else if matches!(ctx.insts[blocks[c].start], Inst::Label(l) if l == else_lbl) {
                    apply_cond(ctx, &mut next, cond, false, term_pos, 0);
                }
            }
        }
        walk_dom(c, next, ctx, blocks, dom, out);
    }
}

pub(super) fn collect_dom_facts(
    facts: &FuncFacts, summaries: &FuncSummaries, insts: &[Inst], blocks: &[BasicBlock], dom: &DomTree,
) -> Vec<DomFacts> {
    let mut out = vec![DomFacts::default(); blocks.len()];
    if !blocks.is_empty() {
        let mut init = DomFacts::default();
        for &r in &facts.nonneg_regs { init.lower_bounds.insert(r, 0); }
        walk_dom(0, init, RangeCtx { facts, summaries, insts }, blocks, dom, &mut out);
    }
    out
}

fn rem_proves_safe(
    ctx: RangeCtx<'_>, df: &DomFacts, base: VReg, len: VReg, trap_pos: usize,
) -> bool {
    if ctx.facts.def_counts.get(&base) != Some(&1) { return false; }
    let Some(&dp) = ctx.facts.def_pos.get(&base) else { return false; };
    let Inst::BinOp { op: IrBinOp::Rem, lhs, rhs, .. } = ctx.insts[dp] else { return false; };
    let rhs_pos = df.lower_bounds.get(&rhs).is_some_and(|&lb| lb >= 1);
    rhs_pos && ctx.facts.nonneg_regs.contains(&lhs) && dp < trap_pos
        && same_len(ctx.facts, ctx.summaries, ctx.insts, len, rhs, dp, trap_pos)
}

pub(super) fn dom_proves_safe(
    ctx: RangeCtx<'_>, df: &DomFacts, idx: VReg, len: VReg, trap_pos: usize,
) -> bool {
    let (base, k, _) = decompose_offset(ctx.facts, ctx.insts, idx);
    let nonneg_ok = if let Some(&c) = ctx.facts.consts.get(&base) {
        c.checked_add(k).is_some_and(|v| v >= 0)
    } else {
        df.lower_bounds.get(&base).is_some_and(|&lb| lb.checked_add(k).is_some_and(|v| v >= 0))
    };
    if !nonneg_ok { return false; }
    if k == 0 && rem_proves_safe(ctx, df, base, len, trap_pos) { return true; }
    for (&(ub_base, ub_len), &(max_off, guard_pos)) in &df.upper_bounds {
        if ub_base != base || k > max_off { continue; }
        let (s, e) = if guard_pos < trap_pos { (guard_pos, trap_pos) } else { (0, ctx.insts.len()) };
        if same_len(ctx.facts, ctx.summaries, ctx.insts, len, ub_len, s, e) {
            return true;
        }
    }
    slice_ub_proves_safe(ctx, df, TrapQuery { base, off: k, len, trap_pos })
}
