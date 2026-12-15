// SPDX-License-Identifier: Apache-2.0

use super::cfg::{inst_def, mutates_memory};
use super::fast_hash::{FastMap, FastSet};
use super::func_attrs::{call_is_pure, call_writes_mem, FuncSummaries};
use super::licm::find_inner_loops;
use super::stack_alias::{
    build_stack_alias_info_with, call_clobbers_addr, is_non_escaped_root, ptrs_may_alias,
    stack_root, StackAliasInfo,
};
use crate::ir::{FuncId, Inst, IrFunc, IrSimdOp, LabelId, VReg};

pub struct FuncMemInfo {
    pub alias: StackAliasInfo,
}

pub struct LoopMemSummary {
    pub has_opaque_call: bool,
    pub has_mem_read_call: bool,
    pub mutating_calls: Vec<(FuncId, Vec<VReg>)>,
    pub reading_calls: Vec<(FuncId, Vec<VReg>)>,
    pub stores64: Vec<(VReg, i32)>,
    pub store_elems: Vec<(VReg, VReg)>,
}

pub fn build_func_mem_info_with(
    insts: &[Inst],
    global_defs: &FastMap<VReg, usize>,
    summaries: &FuncSummaries,
) -> FuncMemInfo {
    FuncMemInfo { alias: build_stack_alias_info_with(insts, global_defs, summaries) }
}

pub fn build_opt_func_mem_info(insts: &[Inst], summaries: &FuncSummaries) -> FuncMemInfo {
    if !insts.iter().any(|i| matches!(i, Inst::StackAddr { .. })) {
        return FuncMemInfo { alias: StackAliasInfo::default() };
    }
    let mut global_defs = FastMap::default();
    for ins in insts { if let Some(d) = inst_def(ins) { *global_defs.entry(d).or_insert(0) += 1; } }
    build_func_mem_info_with(insts, &global_defs, summaries)
}

pub(super) fn run_loop_pass(
    func: &mut IrFunc, summaries: &FuncSummaries, mem_opt: Option<&FuncMemInfo>,
    loops_init: Option<&[(usize, usize)]>,
    step: fn(&mut IrFunc, usize, usize, &FuncMemInfo, &FuncSummaries) -> bool,
) -> bool {
    let mut owned_loops;
    let mut loops = match loops_init { Some(l) => l, None => { owned_loops = find_inner_loops(&func.insts); &owned_loops } };
    if loops.is_empty() { return false; }
    for ins in &func.insts { if let Inst::Label(l) = *ins { func.label_count = func.label_count.max(l.0 + 1); } }
    let owned_mem;
    let mem = match mem_opt { Some(m) => m, None => { owned_mem = build_opt_func_mem_info(&func.insts, summaries); &owned_mem } };
    let mut changed = false;
    for pass in 0..16 {
        if pass > 0 { owned_loops = find_inner_loops(&func.insts); loops = &owned_loops; }
        let mut stepped = false;
        for &(start, end) in loops { if step(func, start, end, mem, summaries) { stepped = true; changed = true; break; } }
        if !stepped { break; }
    }
    changed
}

pub fn summarize_loop_mem(slice: &[Inst], summaries: &FuncSummaries) -> LoopMemSummary {
    let mut summary = LoopMemSummary {
        has_opaque_call: false,
        has_mem_read_call: false,
        mutating_calls: Vec::new(),
        reading_calls: Vec::new(),
        stores64: Vec::new(),
        store_elems: Vec::new(),
    };
    for ins in slice {
        match *ins {
            Inst::Store64 { addr, offset, .. } => summary.stores64.push((addr, offset)),
            Inst::StoreElem { ptr, idx, .. } => summary.store_elems.push((ptr, idx)),
            Inst::Call { func, ref args, .. } => {
                if call_writes_mem(func, summaries) { summary.mutating_calls.push((func, args.clone())); }
                if !call_is_pure(func, summaries) { summary.reading_calls.push((func, args.clone())); }
            }
            Inst::SimdOp {
                op: IrSimdOp::F32Fma | IrSimdOp::TernaryMatVec | IrSimdOp::F64Axpy,
                ..
            } => {
                summary.has_opaque_call = true;
                summary.has_mem_read_call = true;
            }
            _ if mutates_memory(ins) => {
                summary.has_opaque_call = true;
                summary.has_mem_read_call = true;
            }
            _ => {}
        }
    }
    summary
}

pub(super) fn is_non_escaped_stack(v: VReg, mem: &FuncMemInfo) -> Option<u32> {
    is_non_escaped_root(v, &mem.alias)
}

pub(super) fn load64_aliases_store64(addr: VReg, off: i32, s_addr: VReg, s_off: i32, mem: &FuncMemInfo) -> bool {
    ptrs_may_alias(addr, off as i64, s_addr, s_off as i64, &mem.alias)
}

pub(super) fn elem_aliases_ptr(elem_ptr: VReg, other_ptr: VReg, mem: &FuncMemInfo) -> bool {
    if elem_ptr == other_ptr { return true; }
    match (is_non_escaped_stack(elem_ptr, mem), is_non_escaped_stack(other_ptr, mem)) {
        (Some(r1), Some(r2)) => return r1 == r2,
        (Some(_), None) | (None, Some(_)) => return false,
        (None, None) => {}
    }
    if let (Some(r1), Some(r2)) = (stack_root(elem_ptr, &mem.alias), stack_root(other_ptr, &mem.alias)) {
        if r1 != r2 { return false; }
    }
    true
}

fn load_elem_aliases_store_elem(ptr: VReg, idx: VReg, s_ptr: VReg, s_idx: VReg, mem: &FuncMemInfo) -> bool {
    if ptr != s_ptr {
        return elem_aliases_ptr(ptr, s_ptr, mem);
    }
    if let (Some(&c1), Some(&c2)) = (mem.alias.consts.get(&idx), mem.alias.consts.get(&s_idx)) {
        return c1 == c2;
    }
    true
}

fn has_unsafe_ctrl_before(idx: usize, slice: &[Inst]) -> bool {
    let labels: FastSet<LabelId> = slice
        .iter()
        .filter_map(|i| if let Inst::Label(l) = *i { Some(l) } else { None })
        .collect();
    let mut seen_exit_branch = false;
    for (p, ins) in slice[..idx].iter().enumerate() {
        match *ins {
            Inst::Exit { .. } | Inst::Ret { .. } => return true,
            Inst::Jump(t) => {
                if !matches!(slice.get(p + 1), Some(Inst::Label(l)) if *l == t) {
                    return true;
                }
            }
            Inst::Branch { then_lbl, else_lbl, .. } => {
                let in_then = labels.contains(&then_lbl);
                let in_else = labels.contains(&else_lbl);
                if seen_exit_branch || in_then == in_else {
                    return true;
                }
                let in_lbl = if in_then { then_lbl } else { else_lbl };
                if !matches!(slice.get(p + 1), Some(Inst::Label(l)) if *l == in_lbl) {
                    return true;
                }
                seen_exit_branch = true;
            }
            _ => {}
        }
    }
    false
}

pub fn is_hoistable_load(
    inst: &Inst,
    idx: usize,
    slice: &[Inst],
    mem: &FuncMemInfo,
    lmem: &LoopMemSummary,
    summaries: &FuncSummaries,
) -> bool {
    if has_unsafe_ctrl_before(idx, slice) {
        return false;
    }
    match *inst {
        Inst::Load64 { addr, offset, .. } => {
            let non_esc = is_non_escaped_stack(addr, mem).is_some();
            if (lmem.has_opaque_call && !non_esc)
                || lmem.mutating_calls.iter().any(|(f, a)| call_clobbers_addr(*f, a, addr, &mem.alias, summaries))
                || lmem.stores64.iter().any(|&(sa, so)| load64_aliases_store64(addr, offset, sa, so, mem))
                || lmem.store_elems.iter().any(|&(sp, _)| elem_aliases_ptr(sp, addr, mem))
            {
                return false;
            }
            inst_def(inst).is_some()
        }
        Inst::LoadElem { ptr, idx: l_idx, .. } => {
            let non_esc = is_non_escaped_stack(ptr, mem).is_some();
            if (lmem.has_opaque_call && !non_esc)
                || lmem.mutating_calls.iter().any(|(f, a)| call_clobbers_addr(*f, a, ptr, &mem.alias, summaries))
                || lmem.stores64.iter().any(|&(sa, _)| elem_aliases_ptr(ptr, sa, mem))
            {
                return false;
            }
            !lmem.store_elems.iter().any(|&(sp, si)| load_elem_aliases_store_elem(ptr, l_idx, sp, si, mem))
        }
        _ => false,
    }
}
