// SPDX-License-Identifier: Apache-2.0

use std::collections::{HashMap, HashSet};

use super::cfg::inst_def;
use super::func_attrs::FuncSummaries;
use super::licm::find_inner_loops;
use super::licm_mem::{
    build_func_mem_info_with, elem_aliases_ptr, is_non_escaped_stack, load64_aliases_store64,
    summarize_loop_mem, FuncMemInfo, LoopMemSummary,
};
use super::stack_alias::call_passes_stack_root;
use crate::ir::{Inst, IrFunc, LabelId, VReg};

fn record_exit(lbl: LabelId, exit_lbl: &mut Option<LabelId>) -> bool {
    match *exit_lbl {
        None => { *exit_lbl = Some(lbl); true }
        Some(prev) => prev == lbl,
    }
}

enum ExitTarget {
    Unique(usize),
    Shared(LabelId),
}

fn find_loop_exit_target(insts: &[Inst], start: usize, end: usize) -> Option<ExitTarget> {
    let slice = &insts[start..=end];
    let labels: HashSet<LabelId> = slice
        .iter()
        .filter_map(|i| if let Inst::Label(l) = *i { Some(l) } else { None })
        .collect();
    let mut exit_lbl: Option<LabelId> = None;
    for ins in slice {
        match *ins {
            Inst::Ret { .. } | Inst::Exit { .. } => return None,
            Inst::Jump(t) if !labels.contains(&t) => return None,
            Inst::Branch { then_lbl, else_lbl, .. } => {
                if !labels.contains(&then_lbl) && !record_exit(then_lbl, &mut exit_lbl) { return None; }
                if !labels.contains(&else_lbl) && !record_exit(else_lbl, &mut exit_lbl) { return None; }
            }
            _ => {}
        }
    }
    let exit_lbl = exit_lbl?;
    let exit_pos = insts.iter().position(|i| matches!(*i, Inst::Label(l) if l == exit_lbl))?;
    let has_other_pred = insts.iter().enumerate().any(|(i, ins)| {
        !(i >= start && i <= end) && match *ins {
            Inst::Jump(l) => l == exit_lbl,
            Inst::Branch { then_lbl, else_lbl, .. } => then_lbl == exit_lbl || else_lbl == exit_lbl,
            _ => false,
        }
    });
    if !has_other_pred && exit_pos > 0 && matches!(
        insts[exit_pos - 1],
        Inst::Jump(_) | Inst::Branch { .. } | Inst::Ret { .. } | Inst::Exit { .. }
    ) {
        Some(ExitTarget::Unique(exit_pos))
    } else {
        Some(ExitTarget::Shared(exit_lbl))
    }
}

fn header_ctrl_free(slice: &[Inst], idx: usize) -> bool {
    idx > 0 && !slice[1..idx].iter().any(|i| matches!(
        i, Inst::Branch { .. } | Inst::Jump(_) | Inst::Ret { .. } | Inst::Exit { .. } | Inst::Label(_)
    ))
}

fn is_sinkable_store(
    idx: usize,
    slice: &[Inst],
    loop_defs: &HashSet<VReg>,
    mem: &FuncMemInfo,
    lmem: &LoopMemSummary,
) -> bool {
    let Inst::Store64 { src, addr, offset } = slice[idx] else { return false; };
    if !header_ctrl_free(slice, idx) || loop_defs.contains(&src) || loop_defs.contains(&addr) {
        return false;
    }
    let root_opt = is_non_escaped_stack(addr, mem);
    let non_esc = root_opt.is_some();
    let has_call_access = match root_opt {
        Some(r) => lmem.reading_calls.iter().any(|(_, a)| call_passes_stack_root(a, r, &mem.alias)),
        None => !lmem.mutating_calls.is_empty() || !lmem.reading_calls.is_empty(),
    };
    if has_call_access
        || (!non_esc && (lmem.has_opaque_call || lmem.has_mem_read_call))
        || lmem.store_elems.iter().any(|&(sp, _)| elem_aliases_ptr(sp, addr, mem))
    {
        return false;
    }
    for (j, ins) in slice.iter().enumerate() {
        match *ins {
            Inst::Load64 { addr: la, offset: lo, .. }
                if load64_aliases_store64(addr, offset, la, lo, mem) => return false,
            Inst::Store64 { addr: sa, offset: so, .. }
                if j != idx && load64_aliases_store64(addr, offset, sa, so, mem) => return false,
            Inst::LoadElem { ptr, .. } if elem_aliases_ptr(ptr, addr, mem) => return false,
            _ => {}
        }
    }
    true
}

fn rewrite_loop_exit(ins: &mut Inst, old_lbl: LabelId, new_lbl: LabelId) {
    if let Inst::Branch { then_lbl, else_lbl, .. } = ins {
        if *then_lbl == old_lbl { *then_lbl = new_lbl; }
        if *else_lbl == old_lbl { *else_lbl = new_lbl; }
    }
}

fn emit_sunk_loop(
    func: &mut IrFunc,
    target: ExitTarget,
    bounds: (usize, usize),
    sink_set: &HashSet<usize>,
    sunk: &[Inst],
) {
    let (start, end) = bounds;
    let mut out = Vec::with_capacity(func.insts.len() + 4);
    match target {
        ExitTarget::Unique(exit_pos) => {
            for (i, ins) in func.insts.iter().enumerate() {
                if !sink_set.contains(&i) { out.push(ins.clone()); }
                if i == exit_pos { out.extend(sunk.iter().cloned()); }
            }
        }
        ExitTarget::Shared(exit_lbl) => {
            let dedicated = LabelId(func.label_count);
            func.label_count += 1;
            for (i, ins) in func.insts.iter().enumerate() {
                if !sink_set.contains(&i) {
                    let mut cloned = ins.clone();
                    if i >= start && i <= end { rewrite_loop_exit(&mut cloned, exit_lbl, dedicated); }
                    out.push(cloned);
                }
                if i == end {
                    out.push(Inst::Label(dedicated));
                    out.extend(sunk.iter().cloned());
                    out.push(Inst::Jump(exit_lbl));
                }
            }
        }
    }
    func.insts = out;
}

fn try_sink_one_loop(
    func: &mut IrFunc,
    start: usize,
    end: usize,
    mem: &FuncMemInfo,
    summaries: &FuncSummaries,
) -> bool {
    let Some(target) = find_loop_exit_target(&func.insts, start, end) else { return false; };
    let slice = &func.insts[start..=end];
    let loop_defs: HashSet<VReg> = slice.iter().filter_map(inst_def).collect();
    let lmem = summarize_loop_mem(slice, summaries);
    let sink_idxs: Vec<usize> = (1..slice.len())
        .filter(|&idx| is_sinkable_store(idx, slice, &loop_defs, mem, &lmem))
        .collect();
    if sink_idxs.is_empty() { return false; }
    let sink_set: HashSet<usize> = sink_idxs.iter().map(|&r| start + r).collect();
    let sunk: Vec<Inst> = sink_idxs.iter().map(|&r| func.insts[start + r].clone()).collect();
    emit_sunk_loop(func, target, (start, end), &sink_set, &sunk);
    true
}

pub(super) fn sink_loop_stores(func: &mut IrFunc, summaries: &FuncSummaries) {
    let mut loops = find_inner_loops(&func.insts);
    if loops.is_empty() { return; }
    for ins in &func.insts {
        if let Inst::Label(l) = *ins { func.label_count = func.label_count.max(l.0 + 1); }
    }
    let mut global_defs: HashMap<VReg, usize> = HashMap::new();
    for ins in &func.insts {
        if let Some(d) = inst_def(ins) { *global_defs.entry(d).or_insert(0) += 1; }
    }
    let mem = build_func_mem_info_with(&func.insts, &global_defs, summaries);
    for pass in 0..16 {
        if pass > 0 { loops = find_inner_loops(&func.insts); }
        let mut sank = false;
        for &(start, end) in &loops {
            if try_sink_one_loop(func, start, end, &mem, summaries) {
                sank = true;
                break;
            }
        }
        if !sank { break; }
    }
}
