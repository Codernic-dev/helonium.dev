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

pub(super) enum ExitTarget {
    Unique(usize),
    Shared(LabelId),
}

fn push_unique_lbl(exits: &mut Vec<LabelId>, lbl: LabelId) {
    if !exits.contains(&lbl) { exits.push(lbl); }
}

fn classify_exit(insts: &[Inst], start: usize, end: usize, exit_lbl: LabelId) -> Option<ExitTarget> {
    let exit_pos = insts.iter().position(|i| matches!(*i, Inst::Label(l) if l == exit_lbl))?;
    let has_other_pred = insts.iter().enumerate().any(|(i, ins)| {
        !(i >= start && i <= end) && match *ins {
            Inst::Jump(l) => l == exit_lbl,
            Inst::Branch { then_lbl, else_lbl, .. } => then_lbl == exit_lbl || else_lbl == exit_lbl,
            _ => false,
        }
    });
    let term_prev = exit_pos > 0 && matches!(
        insts[exit_pos - 1],
        Inst::Jump(_) | Inst::Branch { .. } | Inst::Ret { .. } | Inst::Exit { .. }
    );
    if !has_other_pred && term_prev { Some(ExitTarget::Unique(exit_pos)) }
    else { Some(ExitTarget::Shared(exit_lbl)) }
}

pub(super) fn find_loop_exit_targets(
    insts: &[Inst], start: usize, end: usize,
) -> Option<Vec<ExitTarget>> {
    let slice = &insts[start..=end];
    let labels: HashSet<LabelId> = slice.iter()
        .filter_map(|i| if let Inst::Label(l) = *i { Some(l) } else { None })
        .collect();
    let mut exit_lbls = Vec::new();
    for ins in slice {
        match *ins {
            Inst::Ret { .. } | Inst::Exit { .. } => return None,
            Inst::Jump(t) if !labels.contains(&t) => push_unique_lbl(&mut exit_lbls, t),
            Inst::Branch { then_lbl, else_lbl, .. } => {
                if !labels.contains(&then_lbl) { push_unique_lbl(&mut exit_lbls, then_lbl); }
                if !labels.contains(&else_lbl) { push_unique_lbl(&mut exit_lbls, else_lbl); }
            }
            _ => {}
        }
    }
    if exit_lbls.is_empty() { return None; }
    exit_lbls.into_iter().map(|lbl| classify_exit(insts, start, end, lbl)).collect()
}

fn header_ctrl_free(slice: &[Inst], idx: usize) -> bool {
    idx > 0 && !slice[1..idx].iter().any(|i| matches!(
        i, Inst::Branch { .. } | Inst::Jump(_) | Inst::Ret { .. } | Inst::Exit { .. } | Inst::Label(_)
    ))
}

fn is_sinkable_store(
    idx: usize, slice: &[Inst], loop_defs: &HashSet<VReg>, mem: &FuncMemInfo, lmem: &LoopMemSummary,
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

fn rewrite_loop_exit_map(ins: &mut Inst, remap: &HashMap<LabelId, LabelId>) {
    match ins {
        Inst::Jump(t) => if let Some(&nl) = remap.get(t) { *t = nl; },
        Inst::Branch { then_lbl, else_lbl, .. } => {
            if let Some(&nl) = remap.get(then_lbl) { *then_lbl = nl; }
            if let Some(&nl) = remap.get(else_lbl) { *else_lbl = nl; }
        }
        _ => {}
    }
}

struct ExitPlan { unique: HashSet<usize>, remap: HashMap<LabelId, LabelId>, tramps: Vec<(LabelId, LabelId)> }

fn build_exit_plan(func: &mut IrFunc, targets: &[ExitTarget]) -> ExitPlan {
    let (mut unique, mut remap, mut tramps) = (HashSet::new(), HashMap::new(), Vec::new());
    for t in targets {
        match *t {
            ExitTarget::Unique(pos) => { unique.insert(pos); }
            ExitTarget::Shared(lbl) => {
                let ded = LabelId(func.label_count);
                func.label_count += 1;
                remap.insert(lbl, ded);
                tramps.push((ded, lbl));
            }
        }
    }
    ExitPlan { unique, remap, tramps }
}

pub(super) fn apply_loop_exits(
    func: &mut IrFunc, targets: &[ExitTarget], bounds: (usize, usize),
    edits: &HashMap<usize, Option<Inst>>, pre_and_exit: (Option<(usize, Inst)>, &[Inst]),
) {
    let ((start, end), (preheader, exit_insts)) = (bounds, pre_and_exit);
    let plan = build_exit_plan(func, targets);
    let mut out = Vec::with_capacity(func.insts.len() + exit_insts.len() * targets.len() + 4);
    for (i, ins) in func.insts.iter().enumerate() {
        if let Some((p_pos, ref p_inst)) = preheader { if i == p_pos { out.push(p_inst.clone()); } }
        match edits.get(&i) {
            Some(None) => {}
            Some(Some(rep)) => out.push(rep.clone()),
            None => {
                let mut c = ins.clone();
                if i >= start && i <= end && !plan.remap.is_empty() { rewrite_loop_exit_map(&mut c, &plan.remap); }
                out.push(c);
            }
        }
        if plan.unique.contains(&i) { out.extend(exit_insts.iter().cloned()); }
        if i == end {
            for &(ded, exit_lbl) in &plan.tramps {
                out.push(Inst::Label(ded));
                out.extend(exit_insts.iter().cloned());
                out.push(Inst::Jump(exit_lbl));
            }
        }
    }
    func.insts = out;
}

fn try_sink_one_loop(
    func: &mut IrFunc, start: usize, end: usize, mem: &FuncMemInfo, summaries: &FuncSummaries,
) -> bool {
    let Some(targets) = find_loop_exit_targets(&func.insts, start, end) else { return false; };
    let slice = &func.insts[start..=end];
    let loop_defs: HashSet<VReg> = slice.iter().filter_map(inst_def).collect();
    let lmem = summarize_loop_mem(slice, summaries);
    let sink_idxs: Vec<usize> = (1..slice.len())
        .filter(|&idx| is_sinkable_store(idx, slice, &loop_defs, mem, &lmem))
        .collect();
    if sink_idxs.is_empty() { return false; }
    let edits: HashMap<usize, Option<Inst>> = sink_idxs.iter().map(|&r| (start + r, None)).collect();
    let sunk: Vec<Inst> = sink_idxs.iter().map(|&r| func.insts[start + r].clone()).collect();
    apply_loop_exits(func, &targets, (start, end), &edits, (None, &sunk));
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
            if try_sink_one_loop(func, start, end, &mem, summaries) { sank = true; break; }
        }
        if !sank { break; }
    }
}
