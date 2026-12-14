// SPDX-License-Identifier: Apache-2.0

use std::collections::{HashMap, HashSet};

use super::cfg::inst_def;
use super::func_attrs::{call_returns_nonneg, FuncSummaries};
use super::func_ret_domain::{is_nonneg_rt_op, is_slice_param};
use crate::ir::{Inst, IrBinOp, IrFunc, IrUnOp, ScalarKind, VReg};

pub(super) fn same_len(facts: &FuncFacts, insts: &[Inst], a: VReg, b: VReg, start: usize, end: usize) -> bool {
    if a == b && !insts[start..end].iter().any(|i| inst_def(i) == Some(a)) { return true; }
    facts.len_origins.get(&a).is_some_and(|&slot| {
        if facts.len_origins.get(&b) != Some(&slot) { return false; }
        let addrs = facts.slot_addrs.get(&slot);
        !insts[start..end].iter().any(|i| match *i {
            Inst::Store64 { addr, .. } => addrs.is_some_and(|s| s.contains(&addr)),
            Inst::Call { .. } | Inst::CallIndirect { .. } | Inst::RtCall { .. } | Inst::Spawn { .. } => true,
            _ => false,
        })
    })
}

pub(super) struct FuncFacts {
    pub param_count: u32,
    pub def_counts: HashMap<VReg, u32>,
    pub def_pos: HashMap<VReg, usize>,
    pub consts: HashMap<VReg, i64>,
    pub nonneg_regs: HashSet<VReg>,
    pub len_origins: HashMap<VReg, u32>,
    pub slot_addrs: HashMap<u32, HashSet<VReg>>,
}

fn inst_proves_nonneg(
    inst: &Inst, func: &IrFunc, facts: &FuncFacts, summaries: &FuncSummaries,
    nonneg: &HashSet<VReg>,
) -> bool {
    match *inst {
        Inst::ConstInt { val, .. } => val >= 0,
        Inst::Mov { src, .. } => nonneg.contains(&src),
        Inst::Call { func: callee, .. } => call_returns_nonneg(callee, summaries),
        Inst::RtCall { op, .. } => is_nonneg_rt_op(op),
        Inst::IntCast { kind: ScalarKind::U8 | ScalarKind::U32, .. } => true,
        Inst::Load64 { addr, offset: 8, .. } => is_slice_param(func, addr),
        Inst::UnOp { op: IrUnOp::Not, .. } => true,
        Inst::BinOp { op: IrBinOp::Eq | IrBinOp::Ne | IrBinOp::Lt | IrBinOp::Le | IrBinOp::Gt | IrBinOp::Ge, .. } => true,
        Inst::BinOp { op: IrBinOp::Rem, lhs, .. } => nonneg.contains(&lhs),
        Inst::BinOp { op: IrBinOp::Div, lhs, rhs, .. } => nonneg.contains(&lhs) && nonneg.contains(&rhs),
        Inst::BinOp { op: IrBinOp::Add, lhs, rhs, .. } => {
            (nonneg.contains(&lhs) && facts.consts.get(&rhs) == Some(&0))
                || (nonneg.contains(&rhs) && facts.consts.get(&lhs) == Some(&0))
        }
        _ => false,
    }
}

fn seed_single_defs(func: &IrFunc, summaries: &FuncSummaries, facts: &mut FuncFacts) {
    let mut stack_offs = HashMap::new();
    for inst in &func.insts {
        if let Inst::StackAddr { dst, byte_offset } = *inst { stack_offs.insert(dst, byte_offset); }
    }
    for inst in &func.insts {
        let Some(d) = inst_def(inst) else { continue; };
        if facts.def_counts.get(&d) != Some(&1) || d.0 < func.param_count { continue; }
        match *inst {
            Inst::ConstInt { val, .. } => { facts.consts.insert(d, val); }
            Inst::Load64 { addr, offset: 8, .. } => {
                if let Some(&s) = stack_offs.get(&addr) { facts.len_origins.insert(d, s); }
            }
            _ => {}
        }
        if inst_proves_nonneg(inst, func, facts, summaries, &facts.nonneg_regs) {
            facts.nonneg_regs.insert(d);
        }
    }
}

pub(super) fn analyze_func(func: &IrFunc, summaries: &FuncSummaries) -> FuncFacts {
    let (mut def_counts, mut def_pos) = (HashMap::new(), HashMap::new());
    let mut slot_addrs: HashMap<u32, HashSet<VReg>> = HashMap::new();
    for (pos, inst) in func.insts.iter().enumerate() {
        if let Some(d) = inst_def(inst) { *def_counts.entry(d).or_insert(0) += 1; def_pos.insert(d, pos); }
        if let Inst::StackAddr { dst, byte_offset } = *inst { slot_addrs.entry(byte_offset).or_default().insert(dst); }
    }
    let mut facts = FuncFacts {
        param_count: func.param_count, def_counts, def_pos,
        consts: HashMap::new(), nonneg_regs: HashSet::new(), len_origins: HashMap::new(), slot_addrs,
    };
    seed_single_defs(func, summaries, &mut facts);
    for _ in 0..4 {
        let mut changed = false;
        for inst in &func.insts {
            let Some(d) = inst_def(inst) else { continue; };
            if facts.def_counts.get(&d) != Some(&1) || d.0 < func.param_count { continue; }
            if let Inst::Mov { src, .. } = *inst {
                if let Some(&slot) = facts.len_origins.get(&src) {
                    if facts.len_origins.insert(d, slot).is_none() { changed = true; }
                }
            }
            if !facts.nonneg_regs.contains(&d)
                && inst_proves_nonneg(inst, func, &facts, summaries, &facts.nonneg_regs)
            {
                facts.nonneg_regs.insert(d);
                changed = true;
            }
        }
        if !changed { break; }
    }
    facts
}

pub(super) fn is_nonneg_before_loop(
    facts: &FuncFacts, summaries: &FuncSummaries, func: &IrFunc, var: VReg,
    loop_start: usize, loop_end: usize,
) -> bool {
    let (mut local_nonneg, mut seen_nonneg) = (facts.nonneg_regs.clone(), false);
    for (i, inst) in func.insts.iter().enumerate() {
        if i >= loop_start && i < loop_end { continue; }
        let Some(d) = inst_def(inst) else { continue; };
        let ok = inst_proves_nonneg(inst, func, facts, summaries, &local_nonneg);
        if ok { local_nonneg.insert(d); } else { local_nonneg.remove(&d); }
        if d == var {
            if ok { seen_nonneg = true; } else { return false; }
        }
    }
    seen_nonneg
}
