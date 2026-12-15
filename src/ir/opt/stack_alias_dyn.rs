// SPDX-License-Identifier: Apache-2.0

use super::cfg::inst_def;
use crate::ir::{Inst, IrBinOp, VReg};
use std::collections::{HashMap, HashSet};

pub(super) fn mark_escaped_elem(
    inst: &Inst,
    stack_regs: &HashMap<VReg, (u32, u32)>,
    dyn_regs: &HashMap<VReg, u32>,
    escaped: &mut HashSet<u32>,
) {
    match *inst {
        Inst::LoadElem { dst, ptr, idx, .. } => {
            if let Some(r) = stack_root_of(idx, stack_regs, dyn_regs) { escaped.insert(r); }
            if let Some(root) = stack_root_of(ptr, stack_regs, dyn_regs) {
                if dst == ptr || stack_root_of(dst, stack_regs, dyn_regs).is_some() { escaped.insert(root); }
            }
        }
        Inst::StoreElem { idx, val, .. } => {
            for r_v in [val, idx] { if let Some(r) = stack_root_of(r_v, stack_regs, dyn_regs) { escaped.insert(r); } }
        }
        _ => {}
    }
}

pub(super) fn stack_root_of(
    v: VReg,
    stack_regs: &HashMap<VReg, (u32, u32)>,
    dyn_stack_regs: &HashMap<VReg, u32>,
) -> Option<u32> {
    stack_regs.get(&v).map(|&(r, _)| r).or_else(|| dyn_stack_regs.get(&v).copied())
}

pub(super) fn try_propagate_dyn_reg(
    inst: &Inst,
    defs: &HashMap<VReg, usize>,
    stack_regs: &HashMap<VReg, (u32, u32)>,
    dyn_stack_regs: &mut HashMap<VReg, u32>,
) -> bool {
    let Some(dst) = inst_def(inst) else { return false; };
    if defs.get(&dst).copied().unwrap_or(0) != 1
        || stack_regs.contains_key(&dst)
        || dyn_stack_regs.contains_key(&dst)
    {
        return false;
    }
    let root = match *inst {
        Inst::Mov { src, .. } => dyn_stack_regs.get(&src).copied(),
        Inst::BinOp { op: IrBinOp::Add, lhs, rhs, .. } => {
            match (stack_root_of(lhs, stack_regs, dyn_stack_regs), stack_root_of(rhs, stack_regs, dyn_stack_regs)) {
                (Some(r), None) | (None, Some(r)) => Some(r),
                _ => None,
            }
        }
        Inst::BinOp { op: IrBinOp::Sub, lhs, rhs, .. } => {
            match (stack_root_of(lhs, stack_regs, dyn_stack_regs), stack_root_of(rhs, stack_regs, dyn_stack_regs)) {
                (Some(r), None) => Some(r),
                _ => None,
            }
        }
        _ => None,
    };
    if let Some(r) = root { dyn_stack_regs.insert(dst, r); return true; }
    false
}
