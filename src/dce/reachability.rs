// SPDX-License-Identifier: Apache-2.0

use std::collections::{BTreeSet, HashMap, VecDeque};
use crate::ir::{Inst, IrFunc, IrModule};
use crate::sema::FuncId;
use super::op_to_subsystem_mask;

fn enqueue_func(
    id_map: &HashMap<FuncId, usize>,
    fid: FuncId,
    q: &mut VecDeque<usize>,
    r: &mut [bool],
) {
    if let Some(&idx) = id_map.get(&fid) {
        if !r[idx] {
            r[idx] = true;
            q.push_back(idx);
        }
    }
}

pub(super) fn find_reachable_indices(ir: &IrModule, extra_roots: &[FuncId]) -> Vec<bool> {
    let mut id_map = HashMap::with_capacity(ir.funcs.len());
    for (i, f) in ir.funcs.iter().enumerate() {
        id_map.insert(f.id, i);
    }
    let mut reachable = vec![false; ir.funcs.len()];
    let mut q = VecDeque::new();
    if let Some(m) = ir.main_func {
        enqueue_func(&id_map, m, &mut q, &mut reachable);
    }
    for &r in extra_roots {
        enqueue_func(&id_map, r, &mut q, &mut reachable);
    }
    while let Some(idx) = q.pop_front() {
        for inst in &ir.funcs[idx].insts {
            match inst {
                Inst::Call { func, .. } | Inst::CallPair { func, .. } | Inst::Spawn { func, .. } | Inst::LoadFuncAddr { func, .. } => {
                    enqueue_func(&id_map, *func, &mut q, &mut reachable);
                }
                _ => {}
            }
        }
    }
    reachable
}

fn remap_inst_calls(insts: &mut [Inst], id_map: &HashMap<FuncId, FuncId>) {
    for inst in insts {
        match inst {
            Inst::Call { func, .. } | Inst::CallPair { func, .. } | Inst::Spawn { func, .. } | Inst::LoadFuncAddr { func, .. } => {
                if let Some(&nid) = id_map.get(func) {
                    *func = nid;
                }
            }
            _ => {}
        }
    }
}

pub(super) fn filter_and_remap_funcs(ir: &mut IrModule, reachable: &[bool]) {
    let old_funcs = std::mem::take(&mut ir.funcs);
    let mut id_map = HashMap::with_capacity(old_funcs.len());
    let mut new_id = 0u32;
    for (idx, f) in old_funcs.iter().enumerate() {
        if reachable[idx] {
            id_map.insert(f.id, FuncId(new_id));
            new_id += 1;
        }
    }
    let mut surviving = Vec::with_capacity(new_id as usize);
    for (idx, mut f) in old_funcs.into_iter().enumerate() {
        if reachable[idx] {
            if let Some(&nid) = id_map.get(&f.id) {
                f.id = nid;
            }
            remap_inst_calls(&mut f.insts, &id_map);
            surviving.push(f);
        }
    }
    ir.funcs = surviving;
    ir.main_func = ir.main_func.and_then(|m| id_map.get(&m).copied());
}

fn collect_used_strings(funcs: &[IrFunc], max_len: usize) -> BTreeSet<u32> {
    let mut used = BTreeSet::new();
    for f in funcs {
        for inst in &f.insts {
            if let Inst::ConstStrPtr { str_id, .. } = inst {
                if (*str_id as usize) < max_len {
                    used.insert(*str_id);
                }
            }
        }
    }
    used
}

fn remap_str_insts(funcs: &mut [IrFunc], str_map: &HashMap<u32, u32>) {
    for f in funcs {
        for inst in &mut f.insts {
            if let Inst::ConstStrPtr { str_id, .. } = inst {
                if let Some(&nid) = str_map.get(str_id) {
                    *str_id = nid;
                }
            }
        }
    }
}

pub(super) fn compact_rodata(ir: &mut IrModule) -> (usize, usize) {
    let before_bytes: usize = ir.strings.iter().map(|s| s.len()).sum();
    let used = collect_used_strings(&ir.funcs, ir.strings.len());
    let mut new_strings = Vec::with_capacity(used.len());
    let mut str_map = HashMap::with_capacity(used.len());
    for old_id in used {
        let nid = new_strings.len() as u32;
        new_strings.push(ir.strings[old_id as usize].clone());
        str_map.insert(old_id, nid);
    }
    remap_str_insts(&mut ir.funcs, &str_map);
    let kept_bytes = new_strings.iter().map(|s| s.len()).sum();
    ir.strings = new_strings;
    (before_bytes, kept_bytes)
}

pub(super) fn calculate_rt_mask(ir: &IrModule) -> u32 {
    let mut mask = 0u32;
    for f in &ir.funcs {
        for inst in &f.insts {
            if let Inst::RtCall { op, .. } = inst {
                mask |= op_to_subsystem_mask(*op);
            }
        }
    }
    mask
}
