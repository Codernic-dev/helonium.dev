// SPDX-License-Identifier: Apache-2.0

use std::collections::{HashMap, HashSet};

use super::cfg::{inst_def, mutates_memory, push_uses};
use crate::ir::{Inst, IrSimdOp, LabelId, VReg};

pub struct FuncMemInfo {
    pub stack_slots: HashMap<VReg, u32>,
    pub escaped_slots: HashSet<u32>,
    pub consts: HashMap<VReg, i64>,
}

pub struct LoopMemSummary {
    pub has_opaque_call: bool,
    pub stores64: Vec<(VReg, i32)>,
    pub store_elems: Vec<(VReg, VReg)>,
}

pub fn build_func_mem_info(insts: &[Inst], global_defs: &HashMap<VReg, usize>) -> FuncMemInfo {
    let mut stack_slots = HashMap::new();
    let mut consts = HashMap::new();
    for ins in insts {
        if let Inst::StackAddr { dst, byte_offset } = *ins {
            stack_slots.insert(dst, byte_offset);
        } else if let Inst::ConstInt { dst, val } = *ins {
            if global_defs.get(&dst).copied().unwrap_or(0) == 1 {
                consts.insert(dst, val);
            }
        }
    }
    let mut escaped_slots = HashSet::new();
    for (&v, &off) in &stack_slots {
        if global_defs.get(&v).copied().unwrap_or(0) != 1 {
            escaped_slots.insert(off);
        }
    }
    let mut uses = Vec::new();
    for ins in insts {
        mark_escaped_uses(ins, &stack_slots, &mut escaped_slots, &mut uses);
    }
    FuncMemInfo { stack_slots, escaped_slots, consts }
}

fn mark_escaped_uses(
    ins: &Inst,
    stack_slots: &HashMap<VReg, u32>,
    escaped: &mut HashSet<u32>,
    uses: &mut Vec<VReg>,
) {
    match *ins {
        Inst::StackAddr { .. } | Inst::Load64 { .. } => {}
        Inst::Store64 { src, .. } => {
            if let Some(&o) = stack_slots.get(&src) {
                escaped.insert(o);
            }
        }
        _ => {
            uses.clear();
            push_uses(ins, uses);
            for u in uses.iter() {
                if let Some(&o) = stack_slots.get(u) {
                    escaped.insert(o);
                }
            }
        }
    }
}

pub fn summarize_loop_mem(slice: &[Inst]) -> LoopMemSummary {
    let mut summary = LoopMemSummary {
        has_opaque_call: false,
        stores64: Vec::new(),
        store_elems: Vec::new(),
    };
    for ins in slice {
        match *ins {
            Inst::Store64 { addr, offset, .. } => summary.stores64.push((addr, offset)),
            Inst::StoreElem { ptr, idx, .. } => summary.store_elems.push((ptr, idx)),
            Inst::SimdOp {
                op: IrSimdOp::F32Fma | IrSimdOp::TernaryMatVec | IrSimdOp::F64Axpy,
                ..
            } => summary.has_opaque_call = true,
            _ if mutates_memory(ins) => summary.has_opaque_call = true,
            _ => {}
        }
    }
    summary
}

fn is_non_escaped_stack(v: VReg, mem: &FuncMemInfo) -> Option<u32> {
    let off = *mem.stack_slots.get(&v)?;
    if mem.escaped_slots.contains(&off) { None } else { Some(off) }
}

fn load64_aliases_store64(addr: VReg, off: i32, s_addr: VReg, s_off: i32, mem: &FuncMemInfo) -> bool {
    if let (Some(&o1), Some(&o2)) = (mem.stack_slots.get(&addr), mem.stack_slots.get(&s_addr)) {
        return o1 == o2 && (off - s_off).abs() < 8;
    }
    if is_non_escaped_stack(addr, mem).is_some() || is_non_escaped_stack(s_addr, mem).is_some() {
        return false;
    }
    true
}

fn load_elem_aliases_store_elem(ptr: VReg, idx: VReg, s_ptr: VReg, s_idx: VReg, mem: &FuncMemInfo) -> bool {
    if ptr != s_ptr {
        return is_non_escaped_stack(ptr, mem).is_none() && is_non_escaped_stack(s_ptr, mem).is_none();
    }
    if let (Some(&c1), Some(&c2)) = (mem.consts.get(&idx), mem.consts.get(&s_idx)) {
        return c1 == c2;
    }
    true
}

fn has_unsafe_ctrl_before(idx: usize, slice: &[Inst]) -> bool {
    let labels: HashSet<LabelId> = slice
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
) -> bool {
    if has_unsafe_ctrl_before(idx, slice) {
        return false;
    }
    match *inst {
        Inst::Load64 { addr, offset, .. } => {
            let non_esc = is_non_escaped_stack(addr, mem).is_some();
            if lmem.has_opaque_call && !non_esc {
                return false;
            }
            if lmem.stores64.iter().any(|&(sa, so)| load64_aliases_store64(addr, offset, sa, so, mem)) {
                return false;
            }
            if !non_esc && !lmem.store_elems.is_empty() {
                return false;
            }
            inst_def(inst).is_some()
        }
        Inst::LoadElem { ptr, idx: l_idx, .. } => {
            if lmem.has_opaque_call {
                return false;
            }
            if lmem.stores64.iter().any(|&(sa, _)| is_non_escaped_stack(sa, mem).is_none()) {
                return false;
            }
            !lmem.store_elems.iter().any(|&(sp, si)| load_elem_aliases_store_elem(ptr, l_idx, sp, si, mem))
        }
        _ => false,
    }
}
