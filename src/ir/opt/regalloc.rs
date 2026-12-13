// SPDX-License-Identifier: Apache-2.0

use super::cfg::{build_blocks, compute_liveness, inst_def, push_uses};
use crate::ir::IrFunc;

#[derive(Copy, Clone, Debug, PartialEq, Eq)]
pub enum VLoc {
    Reg(u8),
    Spill(u32),
}

#[derive(Clone, Debug)]
pub struct RegAllocPlan {
    pub locs: Vec<VLoc>,
    pub used_callee: Vec<u8>,
    pub spill_slots: u32,
}

#[derive(Copy, Clone)]
struct LiveInterval {
    vreg: u32,
    start: usize,
    end: usize,
}

fn extend(bounds: &mut [(usize, usize)], v: u32, pos: usize) {
    if let Some((s, e)) = bounds.get_mut(v as usize) {
        if pos < *s { *s = pos; }
        if pos > *e { *e = pos; }
    }
}

fn build_intervals(func: &IrFunc) -> Vec<LiveInterval> {
    let nv = func.vreg_count as usize;
    let mut bounds = vec![(usize::MAX, 0usize); nv];
    for p in 0..func.param_count.min(func.vreg_count) {
        extend(&mut bounds, p, 0);
    }
    let blocks = build_blocks(&func.insts);
    let (lin, lout) = compute_liveness(func, &blocks);
    let mut uses = Vec::new();
    for (bi, blk) in blocks.iter().enumerate() {
        for &v in &lin[bi] { extend(&mut bounds, v, blk.start); }
        for &v in &lout[bi] { extend(&mut bounds, v, blk.end.saturating_sub(1)); }
        for (offset, inst) in func.insts[blk.start..blk.end].iter().enumerate() {
            let ip = blk.start + offset;
            if let Some(d) = inst_def(inst) { extend(&mut bounds, d.0, ip); }
            uses.clear();
            push_uses(inst, &mut uses);
            for u in &uses { extend(&mut bounds, u.0, ip); }
        }
    }
    (0..nv).filter(|&i| bounds[i].0 != usize::MAX)
        .map(|i| LiveInterval { vreg: i as u32, start: bounds[i].0, end: bounds[i].1 })
        .collect()
}

fn assign_spill(vreg: u32, locs: &mut [VLoc], next_spill: &mut u32) {
    locs[vreg as usize] = VLoc::Spill(*next_spill);
    *next_spill += 1;
}

pub fn allocate_linear_scan(func: &IrFunc, callee_regs: &[u8]) -> RegAllocPlan {
    let nv = func.vreg_count as usize;
    let mut locs = vec![VLoc::Spill(0); nv];
    let mut next_spill = 0u32;
    let mut intervals = build_intervals(func);
    intervals.sort_by_key(|iv| (iv.start, iv.vreg));
    let mut active: Vec<(usize, u32, u8)> = Vec::new(); // (end, vreg, hw_reg)
    let mut free: Vec<u8> = callee_regs.iter().copied().rev().collect();
    for iv in intervals {
        active.retain(|&(a_end, _, hw)| {
            if a_end < iv.start { free.push(hw); false } else { true }
        });
        if let Some(hw) = free.pop() {
            locs[iv.vreg as usize] = VLoc::Reg(hw);
            active.push((iv.end, iv.vreg, hw));
        } else if let Some((max_i, &(max_end, max_v, hw))) = active.iter().enumerate().max_by_key(|(_, a)| a.0) {
            if max_end > iv.end {
                active.swap_remove(max_i);
                assign_spill(max_v, &mut locs, &mut next_spill);
                locs[iv.vreg as usize] = VLoc::Reg(hw);
                active.push((iv.end, iv.vreg, hw));
            } else {
                assign_spill(iv.vreg, &mut locs, &mut next_spill);
            }
        } else {
            assign_spill(iv.vreg, &mut locs, &mut next_spill);
        }
    }
    let mut used_callee: Vec<u8> = locs.iter().filter_map(|l| match l { VLoc::Reg(r) => Some(*r), _ => None }).collect();
    used_callee.sort_unstable();
    used_callee.dedup();
    RegAllocPlan { locs, used_callee, spill_slots: next_spill }
}
