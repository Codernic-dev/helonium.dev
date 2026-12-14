// SPDX-License-Identifier: Apache-2.0

use super::cfg::{inst_def, push_uses};
use crate::ir::{Inst, IrFunc, VReg};
use std::collections::{HashMap, HashSet};

struct SroaInfo {
    stack_regs: HashMap<VReg, u32>,
    escaped_bases: HashSet<u32>,
    access_offs: Vec<(u32, u32)>,
    all_bases: Vec<u32>,
}

fn collect_stack_regs(insts: &[Inst]) -> (HashMap<VReg, u32>, HashMap<VReg, u32>) {
    let mut stack_regs = HashMap::new();
    let mut def_counts = HashMap::new();
    for inst in insts {
        if let Some(d) = inst_def(inst) { *def_counts.entry(d).or_insert(0) += 1; }
        if let Inst::StackAddr { dst, byte_offset } = *inst { stack_regs.insert(dst, byte_offset); }
    }
    loop {
        let mut changed = false;
        for inst in insts {
            if let Inst::Mov { dst, src } = *inst {
                if def_counts.get(&dst).copied().unwrap_or(0) == 1 && !stack_regs.contains_key(&dst) {
                    if let Some(&off) = stack_regs.get(&src) {
                        stack_regs.insert(dst, off);
                        changed = true;
                    }
                }
            }
        }
        if !changed { break; }
    }
    (stack_regs, def_counts)
}

fn eff_offset(base: u32, offset: i32) -> Option<u32> {
    let eff = base as i64 + offset as i64;
    if eff >= 0 && eff <= u32::MAX as i64 { Some(eff as u32) } else { None }
}

fn scan_uses(
    insts: &[Inst], stack_regs: &HashMap<VReg, u32>,
    escaped: &mut HashSet<u32>, access_offs: &mut Vec<(u32, u32)>,
) {
    let mut uses = Vec::new();
    for inst in insts {
        match *inst {
            Inst::StackAddr { .. } => {}
            Inst::Mov { dst, src } if stack_regs.contains_key(&dst) && stack_regs.contains_key(&src) => {}
            Inst::Load64 { dst, addr, offset } => {
                if let Some(&base) = stack_regs.get(&addr) {
                    if dst == addr || stack_regs.contains_key(&dst) { escaped.insert(base); }
                    else if let Some(eff) = eff_offset(base, offset) { access_offs.push((base, eff)); }
                    else { escaped.insert(base); }
                }
            }
            Inst::Store64 { src, addr, offset } => {
                if let Some(&sb) = stack_regs.get(&src) { escaped.insert(sb); }
                if let Some(&base) = stack_regs.get(&addr) {
                    if let Some(eff) = eff_offset(base, offset) { access_offs.push((base, eff)); }
                    else { escaped.insert(base); }
                }
            }
            _ => {
                uses.clear();
                push_uses(inst, &mut uses);
                for u in &uses { if let Some(&base) = stack_regs.get(u) { escaped.insert(base); } }
            }
        }
    }
}

fn build_sroa_info(insts: &[Inst]) -> Option<SroaInfo> {
    let (stack_regs, def_counts) = collect_stack_regs(insts);
    if stack_regs.is_empty() { return None; }
    let mut escaped_bases = HashSet::new();
    for (&v, &off) in &stack_regs {
        if def_counts.get(&v).copied().unwrap_or(0) != 1 { escaped_bases.insert(off); }
    }
    let mut access_offs = Vec::new();
    scan_uses(insts, &stack_regs, &mut escaped_bases, &mut access_offs);
    let mut all_bases: Vec<u32> = stack_regs.values().copied().collect();
    all_bases.sort_unstable();
    all_bases.dedup();
    Some(SroaInfo { stack_regs, escaped_bases, access_offs, all_bases })
}

fn compute_promotable_offsets(info: &SroaInfo) -> HashSet<u32> {
    let mut candidates: Vec<u32> = info.access_offs.iter().map(|&(_, e)| e).collect();
    candidates.sort_unstable();
    candidates.dedup();
    let mut blocked = HashSet::new();
    for &eb in &info.escaped_bases {
        let next_b = info.all_bases.iter().copied().find(|&b| b > eb).unwrap_or(u32::MAX);
        for &c in &candidates {
            if (c as i64 + 8) > eb as i64 && c < next_b { blocked.insert(c); }
        }
    }
    for w in candidates.windows(2) {
        if w[1] - w[0] < 8 { blocked.insert(w[0]); blocked.insert(w[1]); }
    }
    candidates.into_iter().filter(|c| !blocked.contains(c)).collect()
}

fn is_written_before_branch_or_read(insts: &[Inst], target_eff: u32, stack_regs: &HashMap<VReg, u32>) -> bool {
    for inst in insts {
        match *inst {
            Inst::Label(_) | Inst::Jump(_) | Inst::Branch { .. } | Inst::Ret { .. } | Inst::Exit { .. } => return false,
            Inst::Load64 { addr, offset, .. }
                if stack_regs.get(&addr).and_then(|&b| eff_offset(b, offset)) == Some(target_eff) => return false,
            Inst::Store64 { addr, offset, .. }
                if stack_regs.get(&addr).and_then(|&b| eff_offset(b, offset)) == Some(target_eff) => return true,
            _ => {}
        }
    }
    false
}

fn fully_promoted_bases(info: &SroaInfo, promotable: &HashSet<u32>) -> HashSet<u32> {
    let mut fully = HashSet::new();
    for &b in &info.all_bases {
        if info.escaped_bases.contains(&b) { continue; }
        let all_ok = info.access_offs.iter().filter(|&&(ab, _)| ab == b).all(|&(_, eff)| promotable.contains(&eff));
        if all_ok { fully.insert(b); }
    }
    fully
}

fn rewrite_insts(
    func: &mut IrFunc, info: &SroaInfo, promotable: &HashMap<u32, VReg>,
    fully_promoted: &HashSet<u32>, init_zeros: Vec<Inst>,
) {
    let mut out = Vec::with_capacity(func.insts.len() + init_zeros.len());
    out.extend(init_zeros);
    for inst in &func.insts {
        match *inst {
            Inst::StackAddr { byte_offset, .. } if fully_promoted.contains(&byte_offset) => {}
            Inst::Mov { dst, .. } if info.stack_regs.get(&dst).is_some_and(|b| fully_promoted.contains(b)) => {}
            Inst::Store64 { src, addr, offset } => {
                let rep = info.stack_regs.get(&addr).and_then(|&b| eff_offset(b, offset)).and_then(|e| promotable.get(&e));
                if let Some(&sv) = rep { out.push(Inst::Mov { dst: sv, src }); }
                else { out.push(inst.clone()); }
            }
            Inst::Load64 { dst, addr, offset } => {
                let rep = info.stack_regs.get(&addr).and_then(|&b| eff_offset(b, offset)).and_then(|e| promotable.get(&e));
                if let Some(&sv) = rep { out.push(Inst::Mov { dst, src: sv }); }
                else { out.push(inst.clone()); }
            }
            _ => out.push(inst.clone()),
        }
    }
    func.insts = out;
}

pub fn run_sroa(func: &mut IrFunc) {
    let Some(info) = build_sroa_info(&func.insts) else {
        func.local_stack_bytes = 0;
        return;
    };
    let promo_set = compute_promotable_offsets(&info);
    let fully_promoted = fully_promoted_bases(&info, &promo_set);
    if promo_set.is_empty() && fully_promoted.is_empty() { return; }
    let mut sorted_offs: Vec<u32> = promo_set.iter().copied().collect();
    sorted_offs.sort_unstable();
    let mut promotable = HashMap::new();
    let mut init_zeros = Vec::new();
    for eff in sorted_offs {
        let vr = VReg(func.vreg_count);
        func.vreg_count += 1;
        promotable.insert(eff, vr);
        if !is_written_before_branch_or_read(&func.insts, eff, &info.stack_regs) {
            init_zeros.push(Inst::ConstInt { dst: vr, val: 0 });
        }
    }
    rewrite_insts(func, &info, &promotable, &fully_promoted, init_zeros);
    if !func.insts.iter().any(|i| matches!(i, Inst::StackAddr { .. })) {
        func.local_stack_bytes = 0;
    }
}
