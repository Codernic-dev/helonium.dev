// SPDX-License-Identifier: Apache-2.0

use super::cfg::{inst_def, push_uses};
use super::func_attrs::{
    call_arg_is_nocapture, call_arg_is_readonly, call_is_pure, call_writes_mem, FuncSummaries,
};
use crate::ir::{FuncId, Inst, IrBinOp, VReg};
use std::collections::{HashMap, HashSet};

pub struct StackAliasInfo {
    pub stack_regs: HashMap<VReg, (u32, u32)>,
    pub escaped_bases: HashSet<u32>,
    pub all_bases: Vec<u32>,
    pub consts: HashMap<VReg, i64>,
}

pub fn eff_offset(base: u32, offset: i32) -> Option<u32> {
    let eff = base as i64 + offset as i64;
    if eff >= 0 && eff <= u32::MAX as i64 { Some(eff as u32) } else { None }
}

fn add_u32_i64(base: u32, delta: i64) -> Option<u32> {
    let eff = base as i64 + delta;
    if eff >= 0 && eff <= u32::MAX as i64 { Some(eff as u32) } else { None }
}

pub fn count_global_defs(insts: &[Inst]) -> HashMap<VReg, usize> {
    let mut defs = HashMap::new();
    for inst in insts {
        if let Some(d) = inst_def(inst) {
            *defs.entry(d).or_insert(0) += 1;
        }
    }
    defs
}

fn try_propagate_reg(
    inst: &Inst,
    defs: &HashMap<VReg, usize>,
    consts: &HashMap<VReg, i64>,
    stack_regs: &mut HashMap<VReg, (u32, u32)>,
) -> bool {
    let Some(dst) = inst_def(inst) else { return false; };
    if defs.get(&dst).copied().unwrap_or(0) != 1 || stack_regs.contains_key(&dst) {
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

fn mark_escaped_elem(inst: &Inst, stack_regs: &HashMap<VReg, (u32, u32)>, escaped: &mut HashSet<u32>) {
    match *inst {
        Inst::LoadElem { dst, ptr, idx, .. } => {
            if let Some(&(r, _)) = stack_regs.get(&idx) { escaped.insert(r); }
            if let Some(&(root, _)) = stack_regs.get(&ptr) { if dst == ptr || stack_regs.contains_key(&dst) { escaped.insert(root); } }
        }
        Inst::StoreElem { idx, val, .. } => {
            for r_v in [val, idx] { if let Some(&(r, _)) = stack_regs.get(&r_v) { escaped.insert(r); } }
        }
        _ => {}
    }
}
fn mark_escaped_inst(
    inst: &Inst, stack_regs: &HashMap<VReg, (u32, u32)>,
    summaries: &FuncSummaries, escaped: &mut HashSet<u32>, uses: &mut Vec<VReg>,
) {
    match *inst {
        Inst::StackAddr { .. } => {}
        Inst::Mov { dst, src }
            if stack_regs.contains_key(&dst) && stack_regs.contains_key(&src) => {}
        Inst::BinOp { op: IrBinOp::Add | IrBinOp::Sub, dst, .. }
            if stack_regs.contains_key(&dst) => {}
        Inst::Load64 { dst, addr, offset } => {
            if let Some(&(root, cur)) = stack_regs.get(&addr) {
                if dst == addr || stack_regs.contains_key(&dst) || eff_offset(cur, offset).is_none() {
                    escaped.insert(root);
                }
            }
        }
        Inst::Store64 { src, addr, offset } => {
            if let Some(&(sr, _)) = stack_regs.get(&src) { escaped.insert(sr); }
            if let Some(&(root, cur)) = stack_regs.get(&addr) {
                if eff_offset(cur, offset).is_none() { escaped.insert(root); }
            }
        }
        Inst::LoadElem { .. } | Inst::StoreElem { .. } => mark_escaped_elem(inst, stack_regs, escaped),
        Inst::Call { func, ref args, .. } => {
            for (i, a) in args.iter().enumerate() {
                if let Some(&(r, _)) = stack_regs.get(a) {
                    if !call_arg_is_nocapture(func, i, summaries) { escaped.insert(r); }
                }
            }
        }
        _ => {
            uses.clear();
            push_uses(inst, uses);
            for u in uses.iter() { if let Some(&(r, _)) = stack_regs.get(u) { escaped.insert(r); } }
        }
    }
}

pub fn build_stack_alias_info(insts: &[Inst], defs: &HashMap<VReg, usize>) -> StackAliasInfo {
    build_stack_alias_info_with(insts, defs, &FuncSummaries::new())
}

pub fn build_stack_alias_info_with(
    insts: &[Inst], defs: &HashMap<VReg, usize>, summaries: &FuncSummaries,
) -> StackAliasInfo {
    let (mut stack_regs, mut consts) = (HashMap::new(), HashMap::new());
    let (mut escaped_bases, mut all_bases) = (HashSet::new(), Vec::new());
    for inst in insts {
        if let Inst::StackAddr { dst, byte_offset } = *inst {
            all_bases.push(byte_offset);
            if defs.get(&dst).copied().unwrap_or(0) == 1 { stack_regs.insert(dst, (byte_offset, byte_offset)); }
            else { escaped_bases.insert(byte_offset); }
        } else if let Inst::ConstInt { dst, val } = *inst {
            if defs.get(&dst).copied().unwrap_or(0) == 1 { consts.insert(dst, val); }
        }
    }
    if !stack_regs.is_empty() {
        while insts.iter().any(|i| try_propagate_reg(i, defs, &consts, &mut stack_regs)) {}
        let mut uses = Vec::new();
        for inst in insts {
            mark_escaped_inst(inst, &stack_regs, summaries, &mut escaped_bases, &mut uses);
        }
    }
    all_bases.sort_unstable();
    all_bases.dedup();
    StackAliasInfo { stack_regs, escaped_bases, all_bases, consts }
}

pub fn is_non_escaped_addr(v: VReg, info: &StackAliasInfo) -> Option<(u32, u32)> {
    let &(root, cur) = info.stack_regs.get(&v)?;
    if info.escaped_bases.contains(&root) { None } else { Some((root, cur)) }
}

pub fn canon_stack_addr(addr: VReg, offset: i64, info: &StackAliasInfo) -> Option<(u32, i64)> {
    let (root, cur) = is_non_escaped_addr(addr, info)?;
    Some((root, cur as i64 + offset))
}

pub fn ptrs_may_alias(a1: VReg, o1: i64, a2: VReg, o2: i64, info: &StackAliasInfo) -> bool {
    if a1 == a2 { return (o1 - o2).abs() < 8; }
    if let (Some(&(r1, c1)), Some(&(r2, c2))) = (info.stack_regs.get(&a1), info.stack_regs.get(&a2)) {
        if r1 == r2 {
            return ((c1 as i64 + o1) - (c2 as i64 + o2)).abs() < 8;
        }
    }
    if is_non_escaped_addr(a1, info).is_some() || is_non_escaped_addr(a2, info).is_some() {
        return false;
    }
    true
}

pub fn call_passes_stack_root(args: &[VReg], root: u32, info: &StackAliasInfo) -> bool {
    args.iter().any(|a| matches!(info.stack_regs.get(a), Some(&(ar, _)) if ar == root))
}

pub fn call_clobbers_addr(
    func: FuncId, args: &[VReg], addr: VReg, info: &StackAliasInfo, summaries: &FuncSummaries,
) -> bool {
    if !call_writes_mem(func, summaries) { return false; }
    let Some((root, _)) = is_non_escaped_addr(addr, info) else { return true; };
    args.iter().enumerate().any(|(i, arg)| {
        matches!(info.stack_regs.get(arg), Some(&(ar, _)) if ar == root)
            && !call_arg_is_readonly(func, i, summaries)
    })
}

pub fn call_may_access_addr(
    func: FuncId, args: &[VReg], addr: VReg, info: &StackAliasInfo, summaries: &FuncSummaries,
) -> bool {
    if call_is_pure(func, summaries) { return false; }
    let Some((root, _)) = is_non_escaped_addr(addr, info) else { return true; };
    call_passes_stack_root(args, root, info)
}
