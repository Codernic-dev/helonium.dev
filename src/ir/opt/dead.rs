// SPDX-License-Identifier: Apache-2.0

use super::cfg::{build_blocks, inst_defs, push_uses};
use super::fast_hash::{FastMap, FastSet};
use super::func_attrs::{call_is_pure, FuncSummaries};
use crate::ir::{Inst, IrBinOp, IrFunc, LabelId};

pub fn is_pure_inst(inst: &Inst) -> bool {
    matches!(
        inst,
        Inst::ConstInt { .. }
            | Inst::ConstStrPtr { .. }
            | Inst::StackAddr { .. }
            | Inst::Mov { .. }
            | Inst::UnOp { .. }
            | Inst::IntCast { .. }
            | Inst::FloatBinOp { .. }
            | Inst::FloatUnOp { .. }
            | Inst::Float32BinOp { .. }
            | Inst::FloatCast { .. }
            | Inst::Load64 { .. }
            | Inst::LoadElem { .. }
    ) || matches!(inst, Inst::BinOp { op, .. } if !matches!(op, IrBinOp::Div | IrBinOp::Rem))
}

fn strip_unreachable_blocks(func: &mut IrFunc) {
    let blocks = build_blocks(&func.insts);
    if blocks.len() <= 1 { return; }
    let mut reachable = vec![false; blocks.len()];
    let mut work = vec![0usize];
    reachable[0] = true;
    while let Some(bi) = work.pop() {
        for &s in &blocks[bi].succs {
            if !reachable[s] { reachable[s] = true; work.push(s); }
        }
    }
    if reachable.iter().all(|&r| r) { return; }
    let mut kept = Vec::with_capacity(func.insts.len());
    for (bi, blk) in blocks.iter().enumerate() {
        if reachable[bi] { kept.extend(func.insts[blk.start..blk.end].iter().cloned()); }
    }
    func.insts = kept;
}

pub(super) fn strip_fallthrough_jumps(func: &mut IrFunc) {
    if !func.insts.iter().any(|i| matches!(i, Inst::Jump(_))) { return; }
    let mut refs = FastMap::<LabelId, usize>::default();
    for inst in &func.insts {
        match *inst {
            Inst::Jump(l) => *refs.entry(l).or_insert(0) += 1,
            Inst::Branch { then_lbl, else_lbl, .. } => {
                *refs.entry(then_lbl).or_insert(0) += 1;
                *refs.entry(else_lbl).or_insert(0) += 1;
            }
            _ => {}
        }
    }
    let mut out = Vec::with_capacity(func.insts.len());
    let mut skip_label: Option<LabelId> = None;
    for i in 0..func.insts.len() {
        if let Some(sl) = skip_label.take() {
            if matches!(func.insts[i], Inst::Label(l) if l == sl) { continue; }
        }
        if let (Inst::Jump(l1), Some(Inst::Label(l2))) = (&func.insts[i], func.insts.get(i + 1)) {
            if l1 == l2 && refs.get(l1).copied() == Some(1) {
                skip_label = Some(*l1);
                continue;
            }
        }
        out.push(func.insts[i].clone());
    }
    func.insts = out;
}

fn strip_unused_labels(func: &mut IrFunc) {
    if !func.insts.iter().any(|i| matches!(i, Inst::Label(_))) { return; }
    let mut used = FastSet::<LabelId>::default();
    for inst in &func.insts {
        match inst {
            Inst::Jump(l) => { used.insert(*l); }
            Inst::Branch { then_lbl, else_lbl, .. } => {
                used.insert(*then_lbl);
                used.insert(*else_lbl);
            }
            _ => {}
        }
    }
    func.insts.retain(|i| !matches!(i, Inst::Label(l) if !used.contains(l)));
}

fn max_vreg_bound(func: &IrFunc) -> usize {
    let mut max_v = func.vreg_count as usize + 1;
    let mut uses = Vec::new();
    for inst in &func.insts {
        for d in inst_defs(inst).into_iter().flatten() {
            max_v = max_v.max(d.0 as usize + 1);
        }
        uses.clear();
        push_uses(inst, &mut uses);
        for u in &uses {
            max_v = max_v.max(u.0 as usize + 1);
        }
    }
    max_v
}

fn is_pure_with(inst: &Inst, summaries: &FuncSummaries) -> bool {
    is_pure_inst(inst)
        || matches!(inst, Inst::Call { func, .. } | Inst::CallPair { func, .. } if call_is_pure(*func, summaries))
}

fn mark_live_vregs(func: &IrFunc, max_v: usize, summaries: &FuncSummaries) -> (Vec<bool>, Vec<bool>) {
    let mut head = vec![u32::MAX; max_v];
    let mut next = Vec::<(usize, u32)>::new();
    let mut live = vec![false; max_v];
    let mut pure_def = vec![false; func.insts.len()];
    let mut work = Vec::new();
    let mut uses = Vec::new();
    for (idx, inst) in func.insts.iter().enumerate() {
        let defs = inst_defs(inst);
        if is_pure_with(inst, summaries) && defs[0].is_some() {
            pure_def[idx] = true;
            for d in defs.into_iter().flatten() {
                let node = next.len() as u32;
                next.push((idx, head[d.0 as usize]));
                head[d.0 as usize] = node;
            }
            continue;
        }
        uses.clear();
        push_uses(inst, &mut uses);
        for v in &uses {
            let vi = v.0 as usize;
            if !live[vi] { live[vi] = true; work.push(vi); }
        }
    }
    while let Some(vi) = work.pop() {
        let mut cur = head[vi];
        while cur != u32::MAX {
            let (idx, nxt) = next[cur as usize];
            cur = nxt;
            uses.clear();
            push_uses(&func.insts[idx], &mut uses);
            for v in &uses {
                let ui = v.0 as usize;
                if !live[ui] { live[ui] = true; work.push(ui); }
            }
        }
    }
    (live, pure_def)
}

pub fn eliminate_dead_insts(func: &mut IrFunc) {
    eliminate_dead_insts_with(func, &FuncSummaries::default());
}

pub fn eliminate_dead_insts_with(func: &mut IrFunc, summaries: &FuncSummaries) {
    if func.insts.is_empty() { return; }
    if func.insts.iter().any(|i| matches!(i, Inst::Branch { .. } | Inst::Jump(_))) {
        strip_unreachable_blocks(func);
    }
    strip_unused_labels(func);
    let max_v = max_vreg_bound(func);
    let (live, pure_def) = mark_live_vregs(func, max_v, summaries);
    let mut idx = 0usize;
    func.insts.retain(|inst| {
        let i = idx;
        idx += 1;
        !pure_def[i] || inst_defs(inst).into_iter().flatten().any(|d| live[d.0 as usize])
    });
}
