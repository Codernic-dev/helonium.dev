// SPDX-License-Identifier: Apache-2.0

use super::cfg::inst_def;
use super::fast_hash::{FastMap, FastSet};
use super::func_attrs::{call_returns_nonneg, call_writes_mem, FuncSummaries};
use super::func_ret_domain::{is_nonneg_rt_op, is_slice_param};
use crate::ir::{Inst, IrBinOp, IrFunc, IrUnOp, ScalarKind, VReg};

#[derive(Copy, Clone, Debug, PartialEq, Eq, Hash)]
pub(super) enum LenOrigin {
    Slot(u32),
    Param(u32),
}

pub(super) fn has_len_clobber(
    facts: &FuncFacts, summaries: &FuncSummaries, insts: &[Inst],
    orig: LenOrigin, start: usize, end: usize,
) -> bool {
    insts[start..end].iter().any(|i| match *i {
        Inst::Store64 { addr, .. } => match orig {
            LenOrigin::Slot(slot) => facts.slot_addrs.get(&slot).is_some_and(|s| s.contains(&addr)),
            LenOrigin::Param(_) => !facts.slot_addrs.values().any(|s| s.contains(&addr)),
        },
        Inst::Call { func, .. } | Inst::CallPair { func, .. } => call_writes_mem(func, summaries),
        Inst::CallIndirect { .. } | Inst::RtCall { .. } | Inst::Spawn { .. } => true,
        _ => false,
    })
}

fn resolve_mov_start(facts: &FuncFacts, insts: &[Inst], mut v: VReg, mut start: usize) -> (VReg, usize) {
    for _ in 0..6 {
        if facts.def_counts.get(&v) != Some(&1) || v.0 < facts.param_count { break; }
        let Some(&pos) = facts.def_pos.get(&v) else { break; };
        if let Inst::Mov { src, .. } = insts[pos] {
            v = src;
            start = start.min(pos);
        } else {
            break;
        }
    }
    (v, start)
}

pub(super) fn same_len(
    facts: &FuncFacts, summaries: &FuncSummaries, insts: &[Inst],
    a: VReg, b: VReg, start: usize, end: usize,
) -> bool {
    if a == b && !insts[start..end].iter().any(|i| inst_def(i) == Some(a)) { return true; }
    let (ra, s1) = resolve_mov_start(facts, insts, a, start);
    let (rb, s2) = resolve_mov_start(facts, insts, b, s1);
    if ra == rb && !insts[s2..end].iter().any(|i| inst_def(i) == Some(ra)) { return true; }
    let Some(&oa) = facts.len_origins.get(&a) else { return false; };
    facts.len_origins.get(&b) == Some(&oa) && !has_len_clobber(facts, summaries, insts, oa, start, end)
}

pub(super) struct FuncFacts {
    pub param_count: u32,
    pub def_counts: FastMap<VReg, u32>,
    pub def_pos: FastMap<VReg, usize>,
    pub consts: FastMap<VReg, i64>,
    pub nonneg_regs: FastSet<VReg>,
    pub len_origins: FastMap<VReg, LenOrigin>,
    pub slice_origins: FastMap<VReg, LenOrigin>,
    pub slot_addrs: FastMap<u32, FastSet<VReg>>,
}

fn inst_proves_nonneg(
    inst: &Inst, func: &IrFunc, facts: &FuncFacts, summaries: &FuncSummaries,
    nonneg: &FastSet<VReg>,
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

fn seed_single_defs(func: &IrFunc, summaries: &FuncSummaries, facts: &mut FuncFacts) -> FastMap<VReg, u32> {
    let mut stack_offs = FastMap::default();
    for k in 0..func.param_count {
        if is_slice_param(func, VReg(k)) { facts.slice_origins.insert(VReg(k), LenOrigin::Param(k)); }
    }
    for inst in &func.insts {
        if let Inst::StackAddr { dst, byte_offset } = *inst {
            stack_offs.insert(dst, byte_offset);
            if facts.def_counts.get(&dst) == Some(&1) { facts.slice_origins.insert(dst, LenOrigin::Slot(byte_offset)); }
        }
    }
    for inst in &func.insts {
        let Some(d) = inst_def(inst) else { continue; };
        if facts.def_counts.get(&d) != Some(&1) || d.0 < func.param_count { continue; }
        if let Inst::ConstInt { val, .. } = *inst { facts.consts.insert(d, val); }
        if inst_proves_nonneg(inst, func, facts, summaries, &facts.nonneg_regs) {
            facts.nonneg_regs.insert(d);
        }
    }
    stack_offs
}

fn propagate_origins(
    func: &IrFunc, facts: &mut FuncFacts, stack_offs: &FastMap<VReg, u32>, unique_len_stores: &FastMap<u32, VReg>,
) -> bool {
    let mut changed = false;
    for (&slot, &src) in unique_len_stores {
        if let Some(&orig) = facts.len_origins.get(&src) {
            if let Some(addrs) = facts.slot_addrs.get(&slot) {
                for &a in addrs {
                    if facts.slice_origins.get(&a) != Some(&orig) { facts.slice_origins.insert(a, orig); changed = true; }
                }
            }
        }
    }
    for inst in &func.insts {
        let Some(d) = inst_def(inst) else { continue; };
        if facts.def_counts.get(&d) != Some(&1) || d.0 < func.param_count { continue; }
        match *inst {
            Inst::Load64 { addr, offset: 8, .. } => if let Some(&orig) = facts.slice_origins.get(&addr) {
                if facts.len_origins.insert(d, orig).is_none() { changed = true; }
            },
            Inst::Mov { src, .. } => {
                if let Some(&orig) = facts.len_origins.get(&src) { if facts.len_origins.insert(d, orig).is_none() { changed = true; } }
                if let Some(&orig) = facts.slice_origins.get(&src) { if facts.slice_origins.insert(d, orig).is_none() { changed = true; } }
            }
            _ => { let _ = stack_offs; }
        }
    }
    changed
}

pub(super) fn analyze_func(func: &IrFunc, summaries: &FuncSummaries) -> FuncFacts {
    let (mut def_counts, mut def_pos) = (FastMap::default(), FastMap::default());
    let mut slot_addrs: FastMap<u32, FastSet<VReg>> = FastMap::default();
    for (pos, inst) in func.insts.iter().enumerate() {
        if let Some(d) = inst_def(inst) { *def_counts.entry(d).or_insert(0) += 1; def_pos.insert(d, pos); }
        if let Inst::StackAddr { dst, byte_offset } = *inst { slot_addrs.entry(byte_offset).or_default().insert(dst); }
    }
    let mut facts = FuncFacts {
        param_count: func.param_count, def_counts, def_pos,
        consts: FastMap::default(), nonneg_regs: FastSet::default(),
        len_origins: FastMap::default(), slice_origins: FastMap::default(), slot_addrs,
    };
    let stack_offs = seed_single_defs(func, summaries, &mut facts);
    let mut store8_cnt: FastMap<u32, (usize, VReg)> = FastMap::default();
    for inst in &func.insts {
        if let Inst::Store64 { src, addr, offset } = *inst {
            if let Some(&slot) = stack_offs.get(&addr) {
                if offset == 8 { store8_cnt.entry(slot).and_modify(|e| e.0 += 1).or_insert((1, src)); }
                else if (1..16).contains(&offset) { store8_cnt.entry(slot).and_modify(|e| e.0 += 2).or_insert((2, src)); }
            }
        }
    }
    let unique_len_stores: FastMap<u32, VReg> = store8_cnt.into_iter().filter(|&(_, (c, _))| c == 1).map(|(k, (_, s))| (k, s)).collect();
    for _ in 0..6 {
        let mut changed = propagate_origins(func, &mut facts, &stack_offs, &unique_len_stores);
        for inst in &func.insts {
            let Some(d) = inst_def(inst) else { continue; };
            if facts.def_counts.get(&d) != Some(&1) || d.0 < func.param_count { continue; }
            if !facts.nonneg_regs.contains(&d) && inst_proves_nonneg(inst, func, &facts, summaries, &facts.nonneg_regs) {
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
