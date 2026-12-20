// SPDX-License-Identifier: Apache-2.0

use super::bce_facts::{analyze_func, is_nonneg_before_loop, same_len, FuncFacts};
use super::bce_ipa::{decompose_offset, record_call_upper_bounds};
use super::bce_range::{collect_dom_facts, dom_proves_safe, RangeCtx};
use super::cfg::{build_blocks, inst_def, BasicBlock};
use super::dom::build_dom_tree;
use super::fast_hash::{FastMap, FastSet};
use super::func_attrs::FuncSummaries;
use crate::ir::{Inst, IrBinOp, IrFunc, LabelId, VReg};

struct WhileLoop {
    idx_var: VReg, len_var: VReg, max_offset: i64,
    body_blk: usize, body_start: usize, lstart: usize, lend: usize, check_start: usize,
}

struct TrapMatch { idx: VReg, len: VReg, branch_pos: usize, ok_lbl: LabelId }

fn match_bounds_trap(facts: &FuncFacts, insts: &[Inst], pos: usize) -> Option<TrapMatch> {
    if pos + 5 >= insts.len() { return None; }
    let &Inst::BinOp { op: IrBinOp::Lt, dst: neg, lhs: idx, rhs } = &insts[pos] else { return None; };
    if facts.consts.get(&rhs) != Some(&0) { return None; }
    let (&Inst::BinOp { op: IrBinOp::Ge, dst: oob, lhs: idx2, rhs: len }, &Inst::BinOp { op: IrBinOp::Add, dst: bad, lhs, rhs }) = (&insts[pos + 1], &insts[pos + 2]) else { return None; };
    if idx2 != idx || ((lhs != neg || rhs != oob) && (lhs != oob || rhs != neg)) { return None; }
    let (&Inst::Branch { cond, then_lbl: trap_lbl, else_lbl: ok_lbl }, &Inst::Label(l1)) = (&insts[pos + 3], &insts[pos + 4]) else { return None; };
    if cond != bad || l1 != trap_lbl { return None; }
    let exit_ok = match &insts[pos + 5..] {
        [Inst::Exit { code }, ..] => facts.consts.get(code) == Some(&104),
        [Inst::ConstInt { dst, val: 104 }, Inst::Exit { code }, ..] => code == dst,
        _ => false,
    };
    exit_ok.then_some(TrapMatch { idx, len, branch_pos: pos + 3, ok_lbl })
}

fn find_while_loops(facts: &FuncFacts, insts: &[Inst], blocks: &[BasicBlock]) -> Vec<WhileLoop> {
    let mut out = Vec::new();
    for (body_blk, blk) in blocks.iter().enumerate() {
        let (&Inst::Label(body_lbl), true) = (&insts[blk.start], blk.preds.len() == 1) else { continue; };
        let hdr = &blocks[blk.preds[0]];
        let (&Inst::Label(hdr_lbl), &Inst::Branch { cond, then_lbl, else_lbl }) = (&insts[hdr.start], &insts[hdr.end - 1]) else { continue; };
        if then_lbl != body_lbl { continue; }
        let Some((op, lhs, rhs)) = insts[hdr.start..hdr.end].iter().rev().find_map(|i| match *i {
            Inst::BinOp { op: op @ (IrBinOp::Lt | IrBinOp::Le | IrBinOp::Gt | IrBinOp::Ge), dst, lhs, rhs }
                if dst == cond => Some((op, lhs, rhs)),
            _ => None,
        }) else { continue; };
        let (is_le, lhs, rhs) = match op {
            IrBinOp::Gt => (false, rhs, lhs), IrBinOp::Ge => (true, rhs, lhs),
            IrBinOp::Le => (true, lhs, rhs), _ => (false, lhs, rhs),
        };
        let (idx_var, m_lhs, lp) = decompose_offset(facts, insts, lhs);
        let (len_var, off_rhs, rp) = decompose_offset(facts, insts, rhs);
        let Some(m_rhs) = off_rhs.checked_neg() else { continue; };
        if m_lhs < 0 || m_rhs < 0 { continue; }
        let Some(max_offset) = m_lhs.checked_add(m_rhs).and_then(|r| if is_le { r.checked_sub(1) } else { Some(r) })
            .filter(|&m| m >= 0) else { continue; };
        let mut lend = None;
        for (p, inst) in insts.iter().enumerate().skip(blk.start) {
            if matches!(*inst, Inst::Label(l) if l == else_lbl) { break; }
            if matches!(*inst, Inst::Jump(l) if l == hdr_lbl) { lend = Some(p + 1); }
        }
        let Some(lend) = lend else { continue; };
        let check_start = lp.min(rp).min(hdr.start);
        out.push(WhileLoop { idx_var, len_var, max_offset, body_blk, body_start: blk.start, lstart: hdr.start, lend, check_start });
    }
    out
}

fn body_preserves_index(insts: &[Inst], start: usize, trap_pos: usize, loop_end: usize, idx_var: VReg) -> bool {
    let mut early_lbls = FastSet::default();
    for inst in &insts[start..trap_pos] {
        if let Inst::Label(l) = *inst { early_lbls.insert(l); }
        if inst_def(inst) == Some(idx_var) { return false; }
        if matches!(inst, Inst::Call { .. } | Inst::CallPair { .. } | Inst::CallIndirect { .. } | Inst::RtCall { .. } | Inst::Spawn { .. }) {
            return false;
        }
    }
    let (mut consts, mut adds) = (FastMap::default(), FastSet::default());
    for inst in &insts[..loop_end] { if let Inst::ConstInt { dst, val } = *inst { consts.insert(dst, val); } }
    for inst in &insts[trap_pos..loop_end] {
        match *inst {
            Inst::Jump(l) if early_lbls.contains(&l) => return false,
            Inst::Branch { then_lbl, else_lbl, .. } if early_lbls.contains(&then_lbl) || early_lbls.contains(&else_lbl) => return false,
            Inst::BinOp { op: IrBinOp::Add, dst, lhs, rhs }
                if lhs == idx_var && consts.get(&rhs).is_some_and(|&k| k > 0 && k <= 8) => { adds.insert(dst); }
            _ => {}
        }
        if inst_def(inst) == Some(idx_var) {
            let direct = matches!(*inst, Inst::BinOp { op: IrBinOp::Add, lhs, rhs, .. }
                if lhs == idx_var && consts.get(&rhs).is_some_and(|&k| k > 0 && k <= 8));
            let via_mov = matches!(*inst, Inst::Mov { src, .. } if adds.contains(&src));
            if !direct && !via_mov { return false; }
        }
    }
    true
}

fn dominates(idom: &[usize], a: usize, mut b: usize) -> bool {
    while b != usize::MAX {
        if b == a { return true; }
        if b == 0 || idom[b] == b { break; }
        b = idom[b];
    }
    false
}

pub fn eliminate_bounds_checks(func: &mut IrFunc) -> bool {
    eliminate_bounds_checks_with(func, &FuncSummaries::default())
}

fn loop_proves_safe(
    ctx: RangeCtx<'_>, func: &IrFunc, dom: &super::dom::DomTree, loops: &mut Option<Vec<WhileLoop>>,
    blocks: &[BasicBlock], b_idx: usize, trap_pos: usize, base: VReg, k: i64, len: VReg,
) -> bool {
    let blk = &blocks[b_idx];
    let ls = loops.get_or_insert_with(|| find_while_loops(ctx.facts, ctx.insts, blocks));
    ls.iter().any(|lp| {
        dominates(&dom.idom, lp.body_blk, b_idx) && blk.start >= lp.body_start && blk.end <= lp.lend
            && base == lp.idx_var && k >= 0 && k <= lp.max_offset
            && same_len(ctx.facts, ctx.summaries, ctx.insts, len, lp.len_var, lp.check_start, lp.lend)
            && is_nonneg_before_loop(ctx.facts, ctx.summaries, func, lp.idx_var, lp.lstart, lp.lend)
            && body_preserves_index(ctx.insts, lp.body_start, trap_pos, lp.lend, lp.idx_var)
    })
}

pub fn eliminate_bounds_checks_with(func: &mut IrFunc, summaries: &FuncSummaries) -> bool {
    if !func.insts.iter().any(|i| matches!(i, Inst::Exit { .. })) { return false; }
    let facts = analyze_func(func, summaries);
    let blocks = build_blocks(&func.insts);
    let dom = build_dom_tree(&blocks);
    let mut dom_facts = collect_dom_facts(&facts, summaries, &func.insts, &blocks, &dom);
    let mut loops: Option<Vec<WhileLoop>> = None;
    let ctx = RangeCtx { facts: &facts, summaries, insts: &func.insts };
    let mut to_rewrite = Vec::<(usize, LabelId)>::new();
    for (b_idx, blk) in blocks.iter().enumerate() {
        if !(blk.start..blk.end).any(|p| match_bounds_trap(&facts, &func.insts, p).is_some()) { continue; }
        let mut checked = FastSet::<(VReg, VReg)>::default();
        let mut blk_df = std::mem::take(&mut dom_facts[b_idx]);
        for p in blk.start..blk.end {
            if let Some(tm) = match_bounds_trap(&facts, &func.insts, p) {
                let (base, k, _) = decompose_offset(&facts, &func.insts, tm.idx);
                let safe = (k == 0 && checked.contains(&(base, tm.len)))
                    || dom_proves_safe(ctx, &blk_df, tm.idx, tm.len, p)
                    || loop_proves_safe(ctx, func, &dom, &mut loops, &blocks, b_idx, p, base, k, tm.len);
                if safe { to_rewrite.push((tm.branch_pos, tm.ok_lbl)); }
                else if k == 0 { checked.insert((base, tm.len)); }
            } else {
                record_call_upper_bounds(ctx, p, &mut blk_df);
                if let Some(d) = inst_def(&func.insts[p]) { checked.retain(|&(i, l)| i != d && l != d); }
            }
        }
    }
    let changed = !to_rewrite.is_empty();
    for (pos, ok_lbl) in to_rewrite { func.insts[pos] = Inst::Jump(ok_lbl); }
    changed
}

/// Counts remaining bounds-check trap sites (`Exit(104)`) inside a lowered function.
pub fn count_bounds_checks(func: &IrFunc) -> usize {
    func.insts.windows(2).filter(|w| matches!((&w[0], &w[1]), (Inst::ConstInt { val: 104, .. }, Inst::Exit { .. }))).count()
}
