// SPDX-License-Identifier: Apache-2.0

use super::cfg::inst_def;
use crate::ir::{Inst, IrFunc, VReg};
use std::collections::{HashMap, HashSet};

fn collect_stack_addrs(insts: &[Inst]) -> (HashMap<VReg, u32>, HashMap<VReg, u32>) {
    let mut stack_regs = HashMap::new();
    let mut def_counts = HashMap::new();
    for inst in insts {
        if let Some(d) = inst_def(inst) {
            *def_counts.entry(d).or_insert(0) += 1;
        }
        if let Inst::StackAddr { dst, byte_offset } = inst {
            stack_regs.insert(*dst, *byte_offset);
        }
    }
    (stack_regs, def_counts)
}

fn check_allowed_addr_use(
    inst: &Inst, stack_regs: &HashMap<VReg, u32>, escaped: &mut HashSet<u32>,
) {
    match inst {
        Inst::StackAddr { .. } => {}
        Inst::Load64 { dst, addr, offset } => {
            if let Some(&o) = stack_regs.get(addr) { if *offset != 0 || *dst == *addr { escaped.insert(o); } }
        }
        Inst::Store64 { src, addr, offset } => {
            if let Some(&o) = stack_regs.get(src) { escaped.insert(o); }
            if let Some(&o) = stack_regs.get(addr) { if *offset != 0 { escaped.insert(o); } }
        }
        _ => {
            let mut uses = Vec::new();
            super::cfg::push_uses(inst, &mut uses);
            for u in uses {
                if let Some(&o) = stack_regs.get(&u) { escaped.insert(o); }
            }
        }
    }
}

fn is_written_before_branch_or_read(insts: &[Inst], target: u32, regs: &HashMap<VReg, u32>) -> bool {
    for inst in insts {
        match inst {
            Inst::Label(_) | Inst::Jump(_) | Inst::Branch { .. } => return false,
            Inst::Load64 { addr, .. } if regs.get(addr) == Some(&target) => return false,
            Inst::Store64 { addr, offset: 0, .. } if regs.get(addr) == Some(&target) => return true,
            _ => {}
        }
    }
    false
}

pub fn promote_stack_slots(func: &mut IrFunc) {
    let (stack_regs, def_counts) = collect_stack_addrs(&func.insts);
    if stack_regs.is_empty() {
        func.local_stack_bytes = 0;
        return;
    }
    let mut escaped = HashSet::new();
    for (v, off) in &stack_regs {
        if def_counts.get(v).copied().unwrap_or(0) != 1 { escaped.insert(*off); }
    }
    for inst in &func.insts { check_allowed_addr_use(inst, &stack_regs, &mut escaped); }
    let mut offsets: Vec<u32> = stack_regs.values().copied().collect();
    offsets.sort_unstable();
    offsets.dedup();
    let mut promotable = HashMap::<u32, VReg>::new();
    let mut init_zeros = Vec::new();
    for off in offsets {
        if !escaped.contains(&off) && !promotable.contains_key(&off) {
            let vr = VReg(func.vreg_count);
            func.vreg_count += 1;
            promotable.insert(off, vr);
            if !is_written_before_branch_or_read(&func.insts, off, &stack_regs) {
                init_zeros.push(Inst::ConstInt { dst: vr, val: 0 });
            }
        }
    }
    if promotable.is_empty() { return; }
    rewrite_promoted_insts(func, &stack_regs, &promotable, init_zeros);
    if !func.insts.iter().any(|i| matches!(i, Inst::StackAddr { .. })) {
        func.local_stack_bytes = 0;
    }
}

fn rewrite_promoted_insts(
    func: &mut IrFunc, stack_regs: &HashMap<VReg, u32>,
    promotable: &HashMap<u32, VReg>, mut init_zeros: Vec<Inst>,
) {
    let mut out = Vec::with_capacity(func.insts.len() + init_zeros.len());
    let spill_end = func.insts.iter().take_while(|i| matches!(i, Inst::StackAddr { .. } | Inst::Store64 { .. })).count();
    let mut inserted_inits = false;
    for (idx, inst) in func.insts.iter().enumerate() {
        if idx == spill_end && !inserted_inits {
            out.append(&mut init_zeros);
            inserted_inits = true;
        }
        match inst {
            Inst::StackAddr { byte_offset, .. } if promotable.contains_key(byte_offset) => {}
            Inst::Store64 { src, addr, offset: 0 } => {
                if let Some(&sv) = stack_regs.get(addr).and_then(|o| promotable.get(o)) {
                    out.push(Inst::Mov { dst: sv, src: *src });
                } else { out.push(inst.clone()); }
            }
            Inst::Load64 { dst, addr, offset: 0 } => {
                if let Some(&sv) = stack_regs.get(addr).and_then(|o| promotable.get(o)) {
                    out.push(Inst::Mov { dst: *dst, src: sv });
                } else { out.push(inst.clone()); }
            }
            _ => out.push(inst.clone()),
        }
    }
    if !inserted_inits { out.splice(0..0, init_zeros); }
    func.insts = out;
}
