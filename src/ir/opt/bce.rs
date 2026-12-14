// SPDX-License-Identifier: Apache-2.0

use super::cfg::{build_blocks, inst_def};
use crate::ir::{Inst, IrBinOp, IrFunc, LabelId, VReg};
use std::collections::{HashMap, HashSet};

struct TrapMatch {
    idx: VReg,
    len: VReg,
    branch_pos: usize,
    ok_lbl: LabelId,
}

fn match_bounds_trap(insts: &[Inst], pos: usize) -> Option<TrapMatch> {
    if pos + 7 >= insts.len() { return None; }
    let Inst::ConstInt { dst: z, val: 0 } = insts[pos] else { return None; };
    let Inst::BinOp { op: IrBinOp::Lt, dst: neg, lhs: idx, rhs } = insts[pos + 1] else { return None; };
    if rhs != z { return None; }
    let Inst::BinOp { op: IrBinOp::Ge, dst: oob, lhs: idx2, rhs: len } = insts[pos + 2] else { return None; };
    if idx2 != idx { return None; }
    let Inst::BinOp { op: IrBinOp::Add, dst: bad, lhs, rhs } = insts[pos + 3] else { return None; };
    if (lhs != neg || rhs != oob) && (lhs != oob || rhs != neg) { return None; }
    let Inst::Branch { cond, then_lbl: trap_lbl, else_lbl: ok_lbl } = insts[pos + 4] else { return None; };
    if cond != bad { return None; }
    let Inst::Label(l1) = insts[pos + 5] else { return None; };
    if l1 != trap_lbl { return None; }
    let Inst::ConstInt { dst: code, val: 104 } = insts[pos + 6] else { return None; };
    let Inst::Exit { code: c2 } = insts[pos + 7] else { return None; };
    if c2 != code { return None; }
    Some(TrapMatch { idx, len, branch_pos: pos + 4, ok_lbl })
}

fn compute_len_origins(insts: &[Inst]) -> HashMap<VReg, u32> {
    let mut stack_offs = HashMap::new();
    let mut origins = HashMap::new();
    let mut copies = HashMap::new();
    for inst in insts {
        match *inst {
            Inst::StackAddr { dst, byte_offset } => { stack_offs.insert(dst, byte_offset); }
            Inst::Mov { dst, src } => { copies.insert(dst, src); }
            Inst::Load64 { dst, addr, offset: 8 } => {
                if let Some(&o) = stack_offs.get(&addr) { origins.insert(dst, o); }
            }
            _ => {}
        }
    }
    for (&d, &s) in &copies {
        if let Some(&o) = origins.get(&s) { origins.insert(d, o); }
    }
    origins
}

fn slot_written_in_range(insts: &[Inst], slot: u32, start: usize, end: usize) -> bool {
    let mut addrs = HashSet::new();
    for inst in insts {
        if let Inst::StackAddr { dst, byte_offset } = *inst {
            if byte_offset == slot { addrs.insert(dst); }
        }
    }
    insts[start..end].iter().any(|i| matches!(*i, Inst::Store64 { addr, .. } if addrs.contains(&addr)))
}

fn root_vreg(mut v: VReg, insts: &[Inst], limit: usize) -> VReg {
    for _ in 0..4 {
        let mut found = None;
        for inst in &insts[..limit] {
            if let Inst::Mov { dst, src } = *inst { if dst == v { found = Some(src); } }
        }
        if let Some(s) = found { v = s; } else { break; }
    }
    v
}

fn is_nonneg_everywhere_before(insts: &[Inst], var: VReg, loop_start: usize, loop_end: usize) -> bool {
    let mut consts = HashMap::new();
    for (i, inst) in insts.iter().enumerate() {
        if i >= loop_start && i < loop_end { continue; }
        match *inst {
            Inst::ConstInt { dst, val } => { consts.insert(dst, val); if dst == var && val < 0 { return false; } }
            Inst::Mov { dst, src } if dst == var => {
                if !consts.get(&src).is_some_and(|&v| v >= 0) { return false; }
            }
            _ if inst_def(inst) == Some(var) => return false,
            _ => {}
        }
    }
    true
}

fn find_while_lt_header(insts: &[Inst], body_start: usize) -> Option<(VReg, VReg, usize, usize)> {
    let Inst::Label(body_lbl) = insts[body_start] else { return None; };
    let blocks = build_blocks(insts);
    let body_blk = blocks.iter().find(|b| b.start == body_start)?;
    if body_blk.preds.len() != 1 { return None; }
    let hdr = &blocks[body_blk.preds[0]];
    let Inst::Label(hdr_lbl) = insts[hdr.start] else { return None; };
    let Inst::Branch { cond, then_lbl, else_lbl } = insts[hdr.end - 1] else { return None; };
    if then_lbl != body_lbl { return None; }
    let mut lt_pair = None;
    for inst in &insts[hdr.start..hdr.end] {
        if let Inst::BinOp { op: IrBinOp::Lt, dst, lhs, rhs } = *inst {
            if dst == cond { lt_pair = Some((lhs, rhs)); }
        }
    }
    let (lhs, rhs) = lt_pair?;
    let mut loop_end = None;
    for (p, inst) in insts.iter().enumerate().skip(body_start) {
        if matches!(*inst, Inst::Label(l) if l == else_lbl) { break; }
        if matches!(*inst, Inst::Jump(l) if l == hdr_lbl) { loop_end = Some(p + 1); }
    }
    Some((lhs, rhs, hdr.start, loop_end?))
}

fn body_preserves_index(
    insts: &[Inst], start: usize, trap_pos: usize, loop_end: usize, idx_var: VReg,
) -> bool {
    for inst in &insts[start..trap_pos] {
        if inst_def(inst) == Some(idx_var) { return false; }
        if matches!(inst, Inst::Call { .. } | Inst::CallIndirect { .. } | Inst::RtCall { .. }) { return false; }
    }
    let mut consts = HashMap::new();
    let mut adds = HashMap::new();
    for inst in &insts[..loop_end] {
        if let Inst::ConstInt { dst, val } = *inst { consts.insert(dst, val); }
    }
    for inst in &insts[trap_pos..loop_end] {
        if let Inst::BinOp { op: IrBinOp::Add, dst, lhs, rhs } = *inst {
            if lhs == idx_var && consts.get(&rhs).is_some_and(|&k| k > 0 && k <= 8) { adds.insert(dst, ()); }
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

pub fn eliminate_bounds_checks(func: &mut IrFunc) -> bool {
    let origins = compute_len_origins(&func.insts);
    let blocks = build_blocks(&func.insts);
    let mut to_rewrite = Vec::<(usize, LabelId)>::new();
    for blk in &blocks {
        let mut checked = HashSet::<(VReg, VReg)>::new();
        let hdr_info = find_while_lt_header(&func.insts, blk.start);
        for p in blk.start..blk.end {
            if let Some(tm) = match_bounds_trap(&func.insts, p) {
                let idx_r = root_vreg(tm.idx, &func.insts, p);
                if checked.contains(&(idx_r, tm.len)) {
                    to_rewrite.push((tm.branch_pos, tm.ok_lbl));
                    continue;
                }
                if let Some((lhs, rhs, lstart, lend)) = hdr_info {
                    let h_idx = root_vreg(lhs, &func.insts, (lstart + 20).min(func.insts.len()));
                    let orig = origins.get(&rhs).copied();
                    let same_len = tm.len == rhs
                        || orig.is_some_and(|orig_slot| {
                            origins.get(&tm.len).copied() == Some(orig_slot)
                                && !slot_written_in_range(&func.insts, orig_slot, lstart, lend)
                        });
                    if h_idx == idx_r && same_len && is_nonneg_everywhere_before(&func.insts, idx_r, lstart, lend)
                        && body_preserves_index(&func.insts, blk.start, p, lend, idx_r)
                    {
                        to_rewrite.push((tm.branch_pos, tm.ok_lbl));
                        continue;
                    }
                }
                checked.insert((idx_r, tm.len));
            } else if let Some(d) = inst_def(&func.insts[p]) {
                checked.retain(|&(i, l)| i != d && l != d);
            }
        }
    }
    let changed = !to_rewrite.is_empty();
    for (pos, ok_lbl) in to_rewrite { func.insts[pos] = Inst::Jump(ok_lbl); }
    changed
}
