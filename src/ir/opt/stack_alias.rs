// SPDX-License-Identifier: Apache-2.0

use super::cfg::{inst_def, inst_defs, push_uses};
use super::fast_hash::{FastMap, FastSet};
use super::func_attrs::{
    call_arg_is_nocapture, call_arg_is_readonly, call_is_pure, call_writes_mem, FuncSummaries,
};
use super::stack_alias_dyn::{mark_escaped_elem, stack_root_of, try_propagate_dyn_reg};
use crate::ir::{FuncId, Inst, IrBinOp, VReg};

#[derive(Default)]
pub struct StackAliasInfo {
    pub stack_regs: FastMap<VReg, (u32, u32)>,
    pub dyn_stack_regs: FastMap<VReg, u32>,
    pub escaped_bases: FastSet<u32>,
    pub all_bases: Vec<u32>,
    pub consts: FastMap<VReg, i64>,
}

pub fn eff_offset(base: u32, offset: i32) -> Option<u32> {
    let eff = base as i64 + offset as i64;
    (eff >= 0 && eff <= u32::MAX as i64).then_some(eff as u32)
}

fn add_u32_i64(base: u32, delta: i64) -> Option<u32> {
    let eff = base as i64 + delta;
    (eff >= 0 && eff <= u32::MAX as i64).then_some(eff as u32)
}

pub fn count_global_defs(insts: &[Inst]) -> Vec<u32> {
    let mut defs = Vec::new();
    for inst in insts {
        for d in inst_defs(inst).into_iter().flatten() {
            let di = d.0 as usize;
            if di >= defs.len() { defs.resize(di + 1, 0); }
            defs[di] += 1;
        }
    }
    defs
}

fn try_propagate_reg(
    inst: &Inst,
    defs: &[u32],
    consts: &FastMap<VReg, i64>,
    stack_regs: &mut FastMap<VReg, (u32, u32)>,
) -> bool {
    let Some(dst) = inst_def(inst) else { return false; };
    if defs.get(dst.0 as usize).copied().unwrap_or(0) != 1 || stack_regs.contains_key(&dst) {
        return false;
    }
    let resolved = match *inst {
        Inst::Mov { src, .. } => stack_regs.get(&src).copied(),
        Inst::BinOp { op: IrBinOp::Add, lhs, rhs, .. } => {
            if let (Some(&(r, c)), Some(&k)) = (stack_regs.get(&lhs), consts.get(&rhs)) {
                add_u32_i64(c, k).map(|nc| (r, nc))
            } else if let (Some(&(r, c)), Some(&k)) = (stack_regs.get(&rhs), consts.get(&lhs)) {
                add_u32_i64(c, k).map(|nc| (r, nc))
            } else {
                None
            }
        }
        Inst::BinOp { op: IrBinOp::Sub, lhs, rhs, .. } => {
            if let (Some(&(r, c)), Some(&k)) = (stack_regs.get(&lhs), consts.get(&rhs)) {
                add_u32_i64(c, k.wrapping_neg()).map(|nc| (r, nc))
            } else {
                None
            }
        }
        _ => None,
    };
    if let Some(pair) = resolved {
        stack_regs.insert(dst, pair);
        return true;
    }
    false
}

fn mark_escaped_inst(
    inst: &Inst, stack_regs: &FastMap<VReg, (u32, u32)>, dyn_regs: &FastMap<VReg, u32>,
    summaries: &FuncSummaries, escaped: &mut FastSet<u32>, uses: &mut Vec<VReg>,
) {
    let is_trk = |v| stack_root_of(v, stack_regs, dyn_regs).is_some();
    match *inst {
        Inst::StackAddr { .. } => {}
        Inst::Mov { dst, src } if is_trk(dst) && is_trk(src) => {}
        Inst::BinOp { op: IrBinOp::Add | IrBinOp::Sub, dst, .. } if is_trk(dst) => {}
        Inst::Load64 { dst, addr, offset } => {
            if let Some(&(root, cur)) = stack_regs.get(&addr) {
                if dst == addr || is_trk(dst) || eff_offset(cur, offset).is_none() { escaped.insert(root); }
            } else if let Some(&root) = dyn_regs.get(&addr) {
                if dst == addr || is_trk(dst) { escaped.insert(root); }
            }
        }
        Inst::Store64 { src, addr, offset } => {
            if let Some(sr) = stack_root_of(src, stack_regs, dyn_regs) { escaped.insert(sr); }
            if let Some(&(root, cur)) = stack_regs.get(&addr) {
                if eff_offset(cur, offset).is_none() { escaped.insert(root); }
            }
        }
        Inst::LoadElem { .. } | Inst::StoreElem { .. } => mark_escaped_elem(inst, stack_regs, dyn_regs, escaped),
        Inst::Call { func, ref args, .. } | Inst::CallPair { func, ref args, .. } => {
            for (i, a) in args.iter().enumerate() {
                if let Some(r) = stack_root_of(*a, stack_regs, dyn_regs) {
                    if !call_arg_is_nocapture(func, i, summaries) { escaped.insert(r); }
                }
            }
        }
        _ => {
            uses.clear();
            push_uses(inst, uses);
            for u in uses.iter() { if let Some(r) = stack_root_of(*u, stack_regs, dyn_regs) { escaped.insert(r); } }
        }
    }
}

pub fn build_stack_alias_info(insts: &[Inst], defs: &[u32]) -> StackAliasInfo {
    build_stack_alias_info_with(insts, defs, &FuncSummaries::default())
}

pub fn build_stack_alias_info_with(insts: &[Inst], defs: &[u32], summaries: &FuncSummaries) -> StackAliasInfo {
    let (mut stack_regs, mut dyn_stack_regs, mut consts) = (FastMap::default(), FastMap::default(), FastMap::default());
    let (mut escaped_bases, mut all_bases, mut has_addr_arith) = (FastSet::default(), Vec::new(), false);
    for inst in insts {
        match *inst {
            Inst::StackAddr { dst, byte_offset } => {
                all_bases.push(byte_offset);
                if defs.get(dst.0 as usize).copied().unwrap_or(0) == 1 { stack_regs.insert(dst, (byte_offset, byte_offset)); }
                else { escaped_bases.insert(byte_offset); }
            }
            Inst::ConstInt { dst, val } if defs.get(dst.0 as usize).copied().unwrap_or(0) == 1 => { consts.insert(dst, val); }
            Inst::Mov { .. } | Inst::BinOp { op: IrBinOp::Add | IrBinOp::Sub, .. } => has_addr_arith = true,
            _ => {}
        }
    }
    if !stack_regs.is_empty() {
        if has_addr_arith {
            while insts.iter().fold(false, |c, i| c | try_propagate_reg(i, defs, &consts, &mut stack_regs)) {}
            while insts.iter().fold(false, |c, i| c | try_propagate_dyn_reg(i, defs, &stack_regs, &mut dyn_stack_regs)) {}
        }
        let mut uses = Vec::new();
        for inst in insts { mark_escaped_inst(inst, &stack_regs, &dyn_stack_regs, summaries, &mut escaped_bases, &mut uses); }
    }
    all_bases.sort_unstable();
    all_bases.dedup();
    StackAliasInfo { stack_regs, dyn_stack_regs, escaped_bases, all_bases, consts }
}

pub fn stack_root(v: VReg, info: &StackAliasInfo) -> Option<u32> {
    stack_root_of(v, &info.stack_regs, &info.dyn_stack_regs)
}

pub fn is_non_escaped_addr(v: VReg, info: &StackAliasInfo) -> Option<(u32, u32)> {
    info.stack_regs.get(&v).copied().filter(|&(root, _)| !info.escaped_bases.contains(&root))
}

pub fn is_non_escaped_root(v: VReg, info: &StackAliasInfo) -> Option<u32> {
    stack_root(v, info).filter(|root| !info.escaped_bases.contains(root))
}

pub fn canon_stack_addr(addr: VReg, offset: i64, info: &StackAliasInfo) -> Option<(u32, i64)> {
    let (root, cur) = is_non_escaped_addr(addr, info)?;
    Some((root, cur as i64 + offset))
}

pub fn ptrs_may_alias(a1: VReg, o1: i64, a2: VReg, o2: i64, info: &StackAliasInfo) -> bool {
    if a1 == a2 { return (o1 - o2).abs() < 8; }
    if let (Some(&(r1, c1)), Some(&(r2, c2))) = (info.stack_regs.get(&a1), info.stack_regs.get(&a2)) {
        if r1 == r2 { return ((c1 as i64 + o1) - (c2 as i64 + o2)).abs() < 8; }
    }
    if let (Some(r1), Some(r2)) = (stack_root(a1, info), stack_root(a2, info)) { return r1 == r2; }
    !(is_non_escaped_root(a1, info).is_some() || is_non_escaped_root(a2, info).is_some())
}

pub fn call_passes_stack_root(args: &[VReg], root: u32, info: &StackAliasInfo) -> bool {
    args.iter().any(|a| stack_root(*a, info) == Some(root))
}

pub fn call_clobbers_addr(
    func: FuncId, args: &[VReg], addr: VReg, info: &StackAliasInfo, summaries: &FuncSummaries,
) -> bool {
    if !call_writes_mem(func, summaries) { return false; }
    let Some(root) = is_non_escaped_root(addr, info) else { return true; };
    args.iter().enumerate().any(|(i, arg)| {
        stack_root(*arg, info) == Some(root) && !call_arg_is_readonly(func, i, summaries)
    })
}

pub fn call_may_access_addr(
    func: FuncId, args: &[VReg], addr: VReg, info: &StackAliasInfo, summaries: &FuncSummaries,
) -> bool {
    if call_is_pure(func, summaries) { return false; }
    let Some(root) = is_non_escaped_root(addr, info) else { return true; };
    call_passes_stack_root(args, root, info)
}
