// SPDX-License-Identifier: Apache-2.0

use super::bce_range::{collect_dom_facts, decompose_offset, dom_proves_safe, same_len};
use super::cfg::{build_blocks, inst_def, BasicBlock};
use super::dom::build_dom_tree;
use crate::ir::{Inst, IrBinOp, IrFunc, LabelId, VReg};
use std::collections::{HashMap, HashSet};

pub(super) struct FuncFacts {
    pub param_count: u32,
    pub def_counts: HashMap<VReg, u32>,
    pub def_pos: HashMap<VReg, usize>,
    pub consts: HashMap<VReg, i64>,
    pub len_origins: HashMap<VReg, u32>,
    pub slot_addrs: HashMap<u32, HashSet<VReg>>,
}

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

fn analyze_func(func: &IrFunc) -> FuncFacts {
    let (mut def_counts, mut def_pos, mut stack_offs) = (HashMap::new(), HashMap::new(), HashMap::new());
    let mut slot_addrs: HashMap<u32, HashSet<VReg>> = HashMap::new();
    for (pos, inst) in func.insts.iter().enumerate() {
        if let Some(d) = inst_def(inst) { *def_counts.entry(d).or_insert(0) += 1; def_pos.insert(d, pos); }
        if let Inst::StackAddr { dst, byte_offset } = *inst {
            stack_offs.insert(dst, byte_offset);
            slot_addrs.entry(byte_offset).or_default().insert(dst);
        }
    }
    let (mut consts, mut len_origins, mut copies) = (HashMap::new(), HashMap::new(), Vec::new());
    for inst in &func.insts {
        let single = |d: VReg| def_counts.get(&d) == Some(&1) && d.0 >= func.param_count;
        match *inst {
            Inst::ConstInt { dst, val } if single(dst) => { consts.insert(dst, val); }
            Inst::Load64 { dst, addr, offset: 8 } if single(dst) => {
                if let Some(&s) = stack_offs.get(&addr) { len_origins.insert(dst, s); }
            }
            Inst::Mov { dst, src } if single(dst) => copies.push((dst, src)),
            _ => {}
        }
    }
    for _ in 0..4 {
        for &(d, s) in &copies {
            if let Some(&slot) = len_origins.get(&s) { len_origins.insert(d, slot); }
        }
    }
    FuncFacts { param_count: func.param_count, def_counts, def_pos, consts, len_origins, slot_addrs }
}

fn is_nonneg_before_loop(insts: &[Inst], var: VReg, loop_start: usize, loop_end: usize) -> bool {
    let (mut consts, mut seen_nonneg) = (HashMap::new(), false);
    for (i, inst) in insts.iter().enumerate() {
        if i >= loop_start && i < loop_end { continue; }
        match *inst {
            Inst::ConstInt { dst, val } => {
                consts.insert(dst, val);
                if dst == var { if val < 0 { return false; } else { seen_nonneg = true; } }
            }
            Inst::Mov { dst, src } if dst == var => {
                if consts.get(&src).is_some_and(|&v| v >= 0) { seen_nonneg = true; } else { return false; }
            }
            _ if inst_def(inst) == Some(var) => return false,
            _ => {}
        }
    }
    seen_nonneg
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
    let mut early_lbls = HashSet::new();
    for inst in &insts[start..trap_pos] {
        if let Inst::Label(l) = *inst { early_lbls.insert(l); }
        if inst_def(inst) == Some(idx_var) { return false; }
        if matches!(inst, Inst::Call { .. } | Inst::CallIndirect { .. } | Inst::RtCall { .. } | Inst::Spawn { .. }) {
            return false;
        }
    }
    let (mut consts, mut adds) = (HashMap::new(), HashMap::new());
    for inst in &insts[..loop_end] { if let Inst::ConstInt { dst, val } = *inst { consts.insert(dst, val); } }
    for inst in &insts[trap_pos..loop_end] {
        match *inst {
            Inst::Jump(l) if early_lbls.contains(&l) => return false,
            Inst::Branch { then_lbl, else_lbl, .. } if early_lbls.contains(&then_lbl) || early_lbls.contains(&else_lbl) => return false,
            Inst::BinOp { op: IrBinOp::Add, dst, lhs, rhs }
                if lhs == idx_var && consts.get(&rhs).is_some_and(|&k| k > 0 && k <= 8) => { adds.insert(dst, ()); }
            _ => {}
        }
        if inst_def(inst) == Some(idx_var) {
            let direct = matches!(*inst, Inst::BinOp { op: IrBinOp::Add, lhs, rhs, .. }
                if lhs == idx_var && consts.get(&rhs).is_some_and(|&k| k > 0 && k <= 8));
            let via_mov = matches!(*inst, Inst::Mov { src, .. } if adds.contains_key(&src));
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
    let facts = analyze_func(func);
    let blocks = build_blocks(&func.insts);
    let dom = build_dom_tree(&blocks);
    let dom_facts = collect_dom_facts(&facts, &func.insts, &blocks, &dom);
    let loops = find_while_loops(&facts, &func.insts, &blocks);
    let mut to_rewrite = Vec::<(usize, LabelId)>::new();
    for (b_idx, blk) in blocks.iter().enumerate() {
        let mut checked = HashSet::<(VReg, VReg)>::new();
        for p in blk.start..blk.end {
            if let Some(tm) = match_bounds_trap(&facts, &func.insts, p) {
                let (base, k, _) = decompose_offset(&facts, &func.insts, tm.idx);
                let hit_checked = k == 0 && checked.contains(&(base, tm.len));
                let hit_dom = dom_proves_safe(&facts, &func.insts, &dom_facts[b_idx], tm.idx, tm.len, p);
                let hit_loop = loops.iter().any(|lp| {
                    dominates(&dom.idom, lp.body_blk, b_idx) && blk.start >= lp.body_start && blk.end <= lp.lend
                        && base == lp.idx_var && k >= 0 && k <= lp.max_offset
                        && same_len(&facts, &func.insts, tm.len, lp.len_var, lp.check_start, lp.lend)
                        && is_nonneg_before_loop(&func.insts, lp.idx_var, lp.lstart, lp.lend)
                        && body_preserves_index(&func.insts, lp.body_start, p, lp.lend, lp.idx_var)
                });
                if hit_checked || hit_dom || hit_loop { to_rewrite.push((tm.branch_pos, tm.ok_lbl)); }
                else if k == 0 { checked.insert((base, tm.len)); }
            } else if let Some(d) = inst_def(&func.insts[p]) {
                checked.retain(|&(i, l)| i != d && l != d);
            }
        }
    }
    let changed = !to_rewrite.is_empty();
    for (pos, ok_lbl) in to_rewrite { func.insts[pos] = Inst::Jump(ok_lbl); }
    changed
}
