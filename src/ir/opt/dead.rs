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
    let mut keep = vec![false; func.insts.len()];
    for (bi, blk) in blocks.iter().enumerate() {
        if reachable[bi] { keep[blk.start..blk.end].fill(true); }
    }
    let mut idx = 0usize;
    func.insts.retain(|_| { let k = keep[idx]; idx += 1; k });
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
    let has_ft = (0..func.insts.len().saturating_sub(1)).any(|i| {
        matches!((&func.insts[i], &func.insts[i + 1]), (Inst::Jump(l1), Inst::Label(l2)) if l1 == l2 && refs.get(l1).copied() == Some(1))
    });
    if !has_ft { return; }
    let mut out = Vec::with_capacity(func.insts.len());
    let mut iter = std::mem::take(&mut func.insts).into_iter().peekable();
    while let Some(inst) = iter.next() {
        if let Inst::Jump(l1) = inst {
            if matches!(iter.peek(), Some(Inst::Label(l2)) if *l2 == l1) && refs.get(&l1).copied() == Some(1) {
                let _ = iter.next();
                continue;
            }
        }
        out.push(inst);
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

fn is_pure_with(inst: &Inst, summaries: &FuncSummaries) -> bool {
    is_pure_inst(inst)
        || matches!(inst, Inst::Call { func, .. } | Inst::CallPair { func, .. } if call_is_pure(*func, summaries))
}

#[inline]
fn mark_live_v(v: usize, head: &mut Vec<u32>, live: &mut Vec<bool>, work: &mut Vec<usize>) {
    if v >= head.len() { head.resize(v + 1, u32::MAX); live.resize(v + 1, false); }
    if !live[v] { live[v] = true; work.push(v); }
}

fn mark_live_vregs(func: &IrFunc, summaries: &FuncSummaries) -> (Vec<bool>, Vec<bool>) {
    let init_v = func.vreg_count as usize + 1;
    let (mut head, mut live) = (vec![u32::MAX; init_v], vec![false; init_v]);
    let (mut next, mut pure_def, mut work, mut uses) = (Vec::<(usize, u32)>::new(), vec![false; func.insts.len()], Vec::new(), Vec::new());
    for (idx, inst) in func.insts.iter().enumerate() {
        let defs = inst_defs(inst);
        if is_pure_with(inst, summaries) && defs[0].is_some() {
            pure_def[idx] = true;
            for d in defs.into_iter().flatten() {
                let di = d.0 as usize;
                if di >= head.len() { head.resize(di + 1, u32::MAX); live.resize(di + 1, false); }
                let node = next.len() as u32;
                next.push((idx, head[di]));
                head[di] = node;
            }
            continue;
        }
        uses.clear();
        push_uses(inst, &mut uses);
        for v in &uses { mark_live_v(v.0 as usize, &mut head, &mut live, &mut work); }
    }
    while let Some(vi) = work.pop() {
        let mut cur = head[vi];
        while cur != u32::MAX {
            let (idx, nxt) = next[cur as usize];
            cur = nxt;
            uses.clear();
            push_uses(&func.insts[idx], &mut uses);
            for v in &uses { mark_live_v(v.0 as usize, &mut head, &mut live, &mut work); }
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
    let (live, pure_def) = mark_live_vregs(func, summaries);
    let mut idx = 0usize;
    func.insts.retain(|inst| {
        let i = idx;
        idx += 1;
        !pure_def[i] || inst_defs(inst).into_iter().flatten().any(|d| live.get(d.0 as usize).copied().unwrap_or(false))
    });
}
