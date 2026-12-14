// SPDX-License-Identifier: Apache-2.0

use super::cfg::{build_blocks, inst_def, push_uses};
use crate::ir::{Inst, IrBinOp, IrFunc, LabelId};
use std::collections::HashSet;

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
    if blocks.is_empty() { return; }
    let mut reachable = vec![false; blocks.len()];
    let mut work = vec![0usize];
    reachable[0] = true;
    while let Some(bi) = work.pop() {
        for &s in &blocks[bi].succs {
            if !reachable[s] { reachable[s] = true; work.push(s); }
        }
    }
    let mut kept = Vec::with_capacity(func.insts.len());
    for (bi, blk) in blocks.iter().enumerate() {
        if reachable[bi] { kept.extend(func.insts[blk.start..blk.end].iter().cloned()); }
    }
    func.insts = kept;
}

fn strip_unused_labels(func: &mut IrFunc) {
    let mut used = HashSet::<LabelId>::new();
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

pub fn eliminate_dead_insts(func: &mut IrFunc) {
    if func.insts.iter().any(|i| matches!(i, Inst::Branch { .. } | Inst::Jump(_))) {
        strip_unreachable_blocks(func);
    }
    strip_unused_labels(func);
    let mut uses = Vec::new();
    let mut counts = vec![0u32; func.vreg_count as usize + 1];
    loop {
        for inst in &func.insts {
            uses.clear();
            push_uses(inst, &mut uses);
            for v in &uses {
                if (v.0 as usize) < counts.len() { counts[v.0 as usize] += 1; }
            }
        }
        let before = func.insts.len();
        func.insts.retain(|inst| {
            if is_pure_inst(inst) {
                if let Some(d) = inst_def(inst) {
                    return counts.get(d.0 as usize).copied().unwrap_or(0) > 0;
                }
            }
            true
        });
        if func.insts.len() == before { break; }
        counts.fill(0);
    }
}
