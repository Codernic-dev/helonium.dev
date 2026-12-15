// SPDX-License-Identifier: Apache-2.0

use super::cfg::{build_blocks, compute_liveness, inst_defs, push_uses};
use crate::ir::{Inst, IrFunc};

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
    crosses_call: bool,
}

fn extend(bounds: &mut [(usize, usize)], v: u32, pos: usize) {
    if let Some((s, e)) = bounds.get_mut(v as usize) {
        if pos < *s { *s = pos; }
        if pos > *e { *e = pos; }
    }
}

fn collect_call_barriers(insts: &[Inst]) -> Vec<(usize, bool)> {
    insts.iter().enumerate().filter_map(|(i, ins)| match ins {
        Inst::Call { .. } | Inst::CallPair { .. } | Inst::CallIndirect { .. } => Some((i, false)),
        Inst::RtCall { .. } | Inst::Spawn { .. } | Inst::SimdOp { .. }
        | Inst::PrintInt { .. } | Inst::PrintBool { .. } | Inst::PrintStr { .. } => Some((i, true)),
        _ => None,
    }).collect()
}

fn spans_barrier(start: usize, end: usize, barriers: &[(usize, bool)]) -> bool {
    barriers.iter().any(|&(ip, clobbers_args)| {
        if clobbers_args { start <= ip && ip <= end } else { start < ip && ip < end }
    })
}

fn build_intervals(func: &IrFunc, skip_vregs: &[bool]) -> Vec<LiveInterval> {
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
            for d in inst_defs(inst).into_iter().flatten() { extend(&mut bounds, d.0, ip); }
            uses.clear();
            push_uses(inst, &mut uses);
            for u in &uses { extend(&mut bounds, u.0, ip); }
        }
    }
    let barriers = collect_call_barriers(&func.insts);
    (0..nv).filter(|&i| bounds[i].0 != usize::MAX && !skip_vregs.get(i).copied().unwrap_or(false))
        .map(|i| {
            let (start, end) = bounds[i];
            LiveInterval { vreg: i as u32, start, end, crosses_call: spans_barrier(start, end, &barriers) }
        })
        .collect()
}

fn assign_spill(vreg: u32, locs: &mut [VLoc], next_spill: &mut u32) {
    locs[vreg as usize] = VLoc::Spill(*next_spill);
    *next_spill += 1;
}

fn expire_finished(
    active: &mut Vec<(usize, u32, u8, bool)>,
    start: usize,
    free_callee: &mut Vec<u8>,
    free_caller: &mut Vec<u8>,
) {
    active.retain(|&(a_end, _, hw, is_callee)| {
        if a_end < start {
            if is_callee { free_callee.push(hw); } else { free_caller.push(hw); }
            false
        } else {
            true
        }
    });
}

fn try_alloc_from_pool(
    iv: LiveInterval,
    active: &mut Vec<(usize, u32, u8, bool)>,
    pool: &mut Vec<u8>,
    is_callee: bool,
    locs: &mut [VLoc],
    next_spill: &mut u32,
) {
    if let Some(hw) = pool.pop() {
        locs[iv.vreg as usize] = VLoc::Reg(hw);
        active.push((iv.end, iv.vreg, hw, is_callee));
        return;
    }
    let spill_cand = active.iter().enumerate()
        .filter(|(_, a)| a.3 == is_callee)
        .max_by_key(|(_, a)| a.0);
    if let Some((max_i, &(max_end, max_v, hw, _))) = spill_cand {
        if max_end > iv.end {
            active.swap_remove(max_i);
            assign_spill(max_v, locs, next_spill);
            locs[iv.vreg as usize] = VLoc::Reg(hw);
            active.push((iv.end, iv.vreg, hw, is_callee));
            return;
        }
    }
    assign_spill(iv.vreg, locs, next_spill);
}

pub fn allocate_call_aware(
    func: &IrFunc,
    callee_regs: &[u8],
    caller_regs: &[u8],
    skip_vregs: &[bool],
) -> RegAllocPlan {
    let mut locs = vec![VLoc::Spill(0); func.vreg_count as usize];
    let mut next_spill = 0u32;
    let mut intervals = build_intervals(func, skip_vregs);
    intervals.sort_by_key(|iv| (iv.start, iv.vreg));
    let mut active: Vec<(usize, u32, u8, bool)> = Vec::new();
    let mut free_callee: Vec<u8> = callee_regs.iter().copied().rev().collect();
    let mut free_caller: Vec<u8> = caller_regs.iter().copied().rev().collect();
    for iv in intervals {
        expire_finished(&mut active, iv.start, &mut free_callee, &mut free_caller);
        if !iv.crosses_call && (!free_caller.is_empty() || !caller_regs.is_empty()) {
            if let Some(hw) = free_caller.pop() {
                locs[iv.vreg as usize] = VLoc::Reg(hw);
                active.push((iv.end, iv.vreg, hw, false));
                continue;
            }
            if let Some(hw) = free_callee.pop() {
                locs[iv.vreg as usize] = VLoc::Reg(hw);
                active.push((iv.end, iv.vreg, hw, true));
                continue;
            }
            try_alloc_from_pool(iv, &mut active, &mut free_caller, false, &mut locs, &mut next_spill);
        } else {
            try_alloc_from_pool(iv, &mut active, &mut free_callee, true, &mut locs, &mut next_spill);
        }
    }
    let mut used_callee: Vec<u8> = locs.iter().filter_map(|l| match l {
        VLoc::Reg(r) if callee_regs.contains(r) => Some(*r),
        _ => None,
    }).collect();
    used_callee.sort_unstable();
    used_callee.dedup();
    RegAllocPlan { locs, used_callee, spill_slots: next_spill }
}

pub fn allocate_linear_scan(func: &IrFunc, callee_regs: &[u8]) -> RegAllocPlan {
    allocate_call_aware(func, callee_regs, &[], &[])
}
