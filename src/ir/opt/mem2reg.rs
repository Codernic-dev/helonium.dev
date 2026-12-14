// SPDX-License-Identifier: Apache-2.0

use super::cfg::{inst_def, push_uses};
use crate::ir::{Inst, IrFunc, VReg};
use std::collections::{HashMap, HashSet};

fn eff_offset(base: u32, offset: i32) -> Option<u32> {
    let eff = base as i64 + offset as i64;
    (eff >= 0 && eff <= u32::MAX as i64).then_some(eff as u32)
}

fn collect_stack_addrs(insts: &[Inst]) -> (HashMap<VReg, u32>, HashSet<u32>, Vec<u32>) {
    let mut def_counts = HashMap::new();
    let mut raw_addrs = Vec::new();
    let mut all_bases = Vec::new();
    for inst in insts {
        if let Some(d) = inst_def(inst) {
            *def_counts.entry(d).or_insert(0) += 1;
        }
        if let Inst::StackAddr { dst, byte_offset } = *inst {
            raw_addrs.push((dst, byte_offset));
            all_bases.push(byte_offset);
        }
    }
    all_bases.sort_unstable();
    all_bases.dedup();
    let mut stack_regs = HashMap::new();
    let mut escaped = HashSet::new();
    for (dst, off) in raw_addrs {
        if def_counts.get(&dst).copied().unwrap_or(0) == 1 {
            stack_regs.insert(dst, off);
        } else {
            escaped.insert(off);
        }
    }
    (stack_regs, escaped, all_bases)
}

fn scan_addr_uses(
    insts: &[Inst], stack_regs: &HashMap<VReg, u32>, escaped: &mut HashSet<u32>,
) -> Vec<(u32, u32)> {
    let (mut accesses, mut uses) = (Vec::new(), Vec::new());
    for inst in insts {
        match *inst {
            Inst::StackAddr { .. } => {}
            Inst::Load64 { dst, addr, offset } => {
                if let Some(&base) = stack_regs.get(&addr) {
                    if dst == addr || stack_regs.contains_key(&dst) {
                        escaped.insert(base);
                        if let Some(&db) = stack_regs.get(&dst) { escaped.insert(db); }
                    } else if let Some(eff) = eff_offset(base, offset) {
                        accesses.push((base, eff));
                    } else { escaped.insert(base); }
                }
            }
            Inst::Store64 { src, addr, offset } => {
                if let Some(&sb) = stack_regs.get(&src) { escaped.insert(sb); }
                if let Some(&base) = stack_regs.get(&addr) {
                    if let Some(eff) = eff_offset(base, offset) { accesses.push((base, eff)); }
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
    accesses
}

fn compute_promotable_offsets(
    all_bases: &[u32], escaped: &HashSet<u32>, accesses: &[(u32, u32)],
) -> Vec<u32> {
    let mut candidates: Vec<u32> = accesses.iter()
        .filter(|&&(b, _)| !escaped.contains(&b))
        .map(|&(_, e)| e)
        .collect();
    candidates.sort_unstable();
    candidates.dedup();
    let mut blocked = HashSet::new();
    for &eb in escaped {
        let next_b = all_bases.iter().copied().find(|&b| b > eb).unwrap_or(u32::MAX);
        for &c in &candidates {
            if (c as i64 + 8) > eb as i64 && c < next_b { blocked.insert(c); }
        }
    }
    for w in candidates.windows(2) {
        if w[1] - w[0] < 8 { blocked.insert(w[0]); blocked.insert(w[1]); }
    }
    candidates.into_iter().filter(|c| !blocked.contains(c)).collect()
}

fn compute_fully_promoted(
    all_bases: &[u32], escaped: &HashSet<u32>, accesses: &[(u32, u32)], promo: &HashMap<u32, VReg>,
) -> HashSet<u32> {
    all_bases.iter().copied().filter(|&b| {
        !escaped.contains(&b)
            && accesses.iter().filter(|&&(ab, _)| ab == b).all(|&(_, eff)| promo.contains_key(&eff))
    }).collect()
}

fn is_written_before_branch_or_read(insts: &[Inst], target_eff: u32, regs: &HashMap<VReg, u32>) -> bool {
    for inst in insts {
        match *inst {
            Inst::Label(_) | Inst::Jump(_) | Inst::Branch { .. } | Inst::Ret { .. } | Inst::Exit { .. } => return false,
            Inst::Load64 { addr, offset, .. }
                if regs.get(&addr).and_then(|&b| eff_offset(b, offset)) == Some(target_eff) => return false,
            Inst::Store64 { addr, offset, .. }
                if regs.get(&addr).and_then(|&b| eff_offset(b, offset)) == Some(target_eff) => return true,
            _ => {}
        }
    }
    false
}

pub fn promote_stack_slots(func: &mut IrFunc) {
    if !func.insts.iter().any(|i| matches!(i, Inst::StackAddr { .. })) {
        func.local_stack_bytes = 0;
        return;
    }
    let (stack_regs, mut escaped, all_bases) = collect_stack_addrs(&func.insts);
    let accesses = scan_addr_uses(&func.insts, &stack_regs, &mut escaped);
    let offs = compute_promotable_offsets(&all_bases, &escaped, &accesses);
    let mut promotable = HashMap::with_capacity(offs.len());
    let mut init_zeros = Vec::new();
    for eff in offs {
        let vr = VReg(func.vreg_count);
        func.vreg_count += 1;
        promotable.insert(eff, vr);
        if !is_written_before_branch_or_read(&func.insts, eff, &stack_regs) {
            init_zeros.push(Inst::ConstInt { dst: vr, val: 0 });
        }
    }
    let fully = compute_fully_promoted(&all_bases, &escaped, &accesses, &promotable);
    if promotable.is_empty() && fully.is_empty() { return; }
    rewrite_promoted_insts(func, &stack_regs, &promotable, &fully, init_zeros);
    if !func.insts.iter().any(|i| matches!(i, Inst::StackAddr { .. })) {
        func.local_stack_bytes = 0;
    }
}

fn rewrite_promoted_insts(
    func: &mut IrFunc, stack_regs: &HashMap<VReg, u32>, promotable: &HashMap<u32, VReg>,
    fully_promoted: &HashSet<u32>, mut init_zeros: Vec<Inst>,
) {
    let mut out = Vec::with_capacity(func.insts.len() + init_zeros.len());
    let spill_end = func.insts.iter()
        .take_while(|i| matches!(i, Inst::StackAddr { .. } | Inst::Store64 { .. }))
        .count();
    let mut inserted_inits = false;
    for (idx, inst) in func.insts.iter().enumerate() {
        if idx == spill_end && !inserted_inits {
            out.append(&mut init_zeros);
            inserted_inits = true;
        }
        match *inst {
            Inst::StackAddr { byte_offset, .. } if fully_promoted.contains(&byte_offset) => {}
            Inst::Store64 { src, addr, offset } => {
                if let Some(&sv) = stack_regs.get(&addr).and_then(|&b| eff_offset(b, offset)).and_then(|e| promotable.get(&e)) {
                    out.push(Inst::Mov { dst: sv, src });
                } else { out.push(inst.clone()); }
            }
            Inst::Load64 { dst, addr, offset } => {
                if let Some(&sv) = stack_regs.get(&addr).and_then(|&b| eff_offset(b, offset)).and_then(|e| promotable.get(&e)) {
                    out.push(Inst::Mov { dst, src: sv });
                } else { out.push(inst.clone()); }
            }
            _ => out.push(inst.clone()),
        }
    }
    if !inserted_inits { out.splice(0..0, init_zeros); }
    func.insts = out;
}
