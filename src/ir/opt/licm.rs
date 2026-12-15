// SPDX-License-Identifier: Apache-2.0

use super::cfg::{inst_def, inst_defs, push_uses};
use super::fast_hash::{FastMap, FastSet};
use super::func_attrs::{call_is_pure, FuncSummaries};
use super::licm_mem::{build_func_mem_info_with, first_unsafe_ctrl_pos, is_hoistable_load_at, summarize_loop_mem, FuncMemInfo};
use super::stack_alias::StackAliasInfo;
use crate::ir::{Inst, IrBinOp, IrFunc, LabelId, VReg};

fn is_hoistable_pure(inst: &Inst, summaries: &FuncSummaries) -> bool {
    match inst {
        Inst::ConstInt { .. }
        | Inst::ConstStrPtr { .. }
        | Inst::UnOp { .. }
        | Inst::FloatBinOp { .. }
        | Inst::FloatUnOp { .. }
        | Inst::Float32BinOp { .. }
        | Inst::FloatCast { .. }
        | Inst::IntCast { .. } => true,
        Inst::BinOp { op, .. } => !matches!(op, IrBinOp::Div | IrBinOp::Rem),
        Inst::Call { func, .. } => call_is_pure(*func, summaries),
        _ => false,
    }
}

pub(super) fn find_inner_loops(insts: &[Inst]) -> Vec<(usize, usize)> {
    if !insts.iter().any(|i| matches!(i, Inst::Jump(_))) { return Vec::new(); }
    let mut lbl_pos = FastMap::default();
    for (i, inst) in insts.iter().enumerate() {
        if let Inst::Label(l) = *inst {
            lbl_pos.insert(l, i);
        }
    }
    let mut loops = Vec::new();
    for (i, inst) in insts.iter().enumerate() {
        if let Inst::Jump(target) = *inst {
            if let Some(&start) = lbl_pos.get(&target) {
                if start < i && !has_inner_label(&insts[start + 1..i], target) {
                    loops.push((start, i));
                }
            }
        }
    }
    loops
}

fn has_inner_label(slice: &[Inst], target: LabelId) -> bool {
    slice.iter().any(|ins| matches!(*ins, Inst::Label(l) if l == target))
}

fn collect_invariant_indices(
    slice: &[Inst], global_defs: &FastMap<VReg, usize>, mem: &FuncMemInfo, summaries: &FuncSummaries,
) -> Vec<usize> {
    let lmem = summarize_loop_mem(slice, summaries);
    let (mut def_counts, mut seen_uses) = (FastMap::<VReg, u32>::default(), FastSet::<VReg>::default());
    let (mut used_before, mut uses) = (vec![false; slice.len()], Vec::new());
    for (idx, ins) in slice.iter().enumerate() {
        for d in inst_defs(ins).into_iter().flatten() { *def_counts.entry(d).or_insert(0) += 1; }
        if let Some(d) = inst_def(ins) { used_before[idx] = seen_uses.contains(&d); }
        uses.clear();
        push_uses(ins, &mut uses);
        seen_uses.extend(uses.iter().copied());
    }
    let unsafe_from = if slice.iter().any(|i| matches!(i, Inst::Load64 { .. } | Inst::LoadElem { .. })) {
        first_unsafe_ctrl_pos(slice)
    } else { 0 };
    let mut hoisted = vec![false; slice.len()];
    loop {
        let mut changed = false;
        for (idx, ins) in slice.iter().enumerate() {
            if idx == 0 || hoisted[idx] || used_before[idx] { continue; }
            if !is_hoistable_pure(ins, summaries)
                && (idx > unsafe_from || !is_hoistable_load_at(ins, mem, &lmem, summaries))
            { continue; }
            let Some(d) = inst_def(ins) else { continue; };
            if global_defs.get(&d).copied().unwrap_or(0) != 1 { continue; }
            uses.clear();
            push_uses(ins, &mut uses);
            if uses.iter().all(|u| def_counts.get(u).copied().unwrap_or(0) == 0) {
                hoisted[idx] = true;
                if let Some(c) = def_counts.get_mut(&d) { *c -= 1; }
                changed = true;
            }
        }
        if !changed { break; }
    }
    (0..slice.len()).filter(|&i| hoisted[i]).collect()
}

pub(super) fn preheader_insert_pos(insts: &[Inst], start: usize, end: usize) -> Option<usize> {
    let Inst::Label(hdr) = insts[start] else { return None; };
    let has_fallthrough_jump = start > 0 && matches!(insts[start - 1], Inst::Jump(l) if l == hdr);
    let insert_pos = if has_fallthrough_jump { start - 1 } else { start };
    for (i, ins) in insts.iter().enumerate() {
        if (i >= start && i <= end) || i == insert_pos { continue; }
        let targets_hdr = match *ins {
            Inst::Jump(l) => l == hdr,
            Inst::Branch { then_lbl, else_lbl, .. } => then_lbl == hdr || else_lbl == hdr,
            _ => false,
        };
        if targets_hdr { return None; }
    }
    Some(insert_pos)
}

fn select_non_overlapping_loops(
    insts: &[Inst],
    loops: &[(usize, usize)],
    done: &mut FastSet<LabelId>,
) -> (Vec<(usize, usize, usize)>, bool) {
    let mut selected: Vec<(usize, usize, usize)> = Vec::new();
    let mut skipped_overlap = false;
    for &(start, end) in loops {
        let Inst::Label(hdr) = insts[start] else { continue; };
        if done.contains(&hdr) { continue; }
        let Some(insert_pos) = preheader_insert_pos(insts, start, end) else { continue; };
        if selected.iter().any(|&(s, e, _)| start <= e && s <= end) {
            skipped_overlap = true;
            continue;
        }
        done.insert(hdr);
        selected.push((start, end, insert_pos));
    }
    selected.sort_unstable_by_key(|a| std::cmp::Reverse(a.0));
    (selected, skipped_overlap)
}

fn hoist_loop(
    insts: &mut Vec<Inst>,
    bounds: (usize, usize, usize),
    global_defs: &FastMap<VReg, usize>,
    mem: &FuncMemInfo,
    summaries: &FuncSummaries,
) -> bool {
    let (start, end, insert_pos) = bounds;
    let inv = collect_invariant_indices(&insts[start..=end], global_defs, mem, summaries);
    if inv.is_empty() { return false; }
    let inv_set: FastSet<usize> = inv.iter().map(|&rel| start + rel).collect();
    let mut out = Vec::with_capacity(insts.len());
    out.extend_from_slice(&insts[..insert_pos]);
    for &idx in &inv {
        out.push(insts[start + idx].clone());
    }
    for (i, ins) in insts.iter().enumerate().skip(insert_pos) {
        if !inv_set.contains(&i) {
            out.push(ins.clone());
        }
    }
    *insts = out;
    true
}

pub fn run_licm(func: &mut IrFunc) {
    run_licm_with(func, &FuncSummaries::default());
}

pub fn run_licm_with(func: &mut IrFunc, summaries: &FuncSummaries) {
    let _ = run_licm_tracked(func, summaries);
}

pub(super) fn run_licm_tracked(func: &mut IrFunc, summaries: &FuncSummaries) -> bool {
    let mut loops = find_inner_loops(&func.insts);
    if loops.is_empty() { return false; }
    let mut global_defs: FastMap<VReg, usize> = FastMap::default();
    for ins in &func.insts {
        if let Some(d) = inst_def(ins) { *global_defs.entry(d).or_insert(0) += 1; }
    }
    let mem = if func.insts.iter().any(|i| matches!(i, Inst::StackAddr { .. })) {
        build_func_mem_info_with(&func.insts, &global_defs, summaries)
    } else {
        FuncMemInfo { alias: StackAliasInfo::default() }
    };
    let mut done: FastSet<LabelId> = FastSet::default();
    let mut hoisted = false;
    for pass in 0..16 {
        if pass > 0 { loops = find_inner_loops(&func.insts); }
        let (selected, skipped_overlap) = select_non_overlapping_loops(&func.insts, &loops, &mut done);
        if selected.is_empty() { break; }
        for bounds in selected {
            hoisted |= hoist_loop(&mut func.insts, bounds, &global_defs, &mem, summaries);
        }
        if !skipped_overlap { break; }
    }
    let (m_opt, l_opt) = if hoisted { (None, None) } else { (Some(&mem), Some(loops.as_slice())) };
    let sank = super::licm_sink::sink_loop_stores_with(func, summaries, m_opt, l_opt);
    let (m_opt2, l_opt2) = if hoisted || sank { (None, None) } else { (Some(&mem), Some(loops.as_slice())) };
    let promo = super::licm_promo::promote_loop_accumulators_with(func, summaries, m_opt2, l_opt2);
    hoisted || sank || promo
}
