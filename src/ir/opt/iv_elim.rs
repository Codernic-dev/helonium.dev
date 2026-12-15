// SPDX-License-Identifier: Apache-2.0

use std::collections::{HashMap, HashSet};

use super::cfg::{inst_def, push_uses, rewrite_uses};
use crate::ir::{Inst, IrBinOp, IrFunc, LabelId, VReg};

#[derive(Copy, Clone, PartialEq, Eq)]
enum ValSpec {
    Const(i64),
    Reg(VReg),
}

struct IvInfo {
    var: VReg,
    init: ValSpec,
    step: ValSpec,
    update_pos: usize,
    helper_pos: Option<usize>,
}

struct LoopCtx {
    start: usize,
    end: usize,
    defs: HashMap<VReg, usize>,
    consts: HashMap<VReg, i64>,
    loop_defs: HashSet<VReg>,
    in_loop_defs: HashMap<VReg, usize>,
}

fn find_inner_loops(insts: &[Inst]) -> Vec<(usize, usize)> {
    if !insts.iter().any(|i| matches!(i, Inst::Jump(_))) { return Vec::new(); }
    let mut lbl_pos = HashMap::new();
    for (i, inst) in insts.iter().enumerate() {
        if let Inst::Label(l) = *inst { lbl_pos.insert(l, i); }
    }
    let mut loops = Vec::new();
    for (i, inst) in insts.iter().enumerate() {
        if let Inst::Jump(target) = *inst {
            if let Some(&start) = lbl_pos.get(&target) {
                if start < i && !insts[start + 1..i].iter().any(|x| matches!(*x, Inst::Label(l) if l == target)) {
                    loops.push((start, i));
                }
            }
        }
    }
    loops
}

fn build_loop_ctx(insts: &[Inst], start: usize, end: usize) -> LoopCtx {
    let mut defs = HashMap::new();
    let mut consts = HashMap::new();
    for ins in insts {
        if let Some(d) = inst_def(ins) { *defs.entry(d).or_insert(0) += 1; }
    }
    for ins in insts {
        if let Inst::ConstInt { dst, val } = *ins {
            if defs.get(&dst).copied().unwrap_or(0) == 1 { consts.insert(dst, val); }
        }
    }
    let mut loop_defs = HashSet::new();
    let mut in_loop_defs = HashMap::new();
    for ins in &insts[start..=end] {
        if let Some(d) = inst_def(ins) {
            loop_defs.insert(d);
            *in_loop_defs.entry(d).or_insert(0) += 1;
        }
    }
    LoopCtx { start, end, defs, consts, loop_defs, in_loop_defs }
}

fn loop_tail_start(insts: &[Inst], start: usize, end: usize) -> Option<usize> {
    let mut tail = start;
    for (i, ins) in insts.iter().enumerate().take(end).skip(start) {
        if matches!(ins, Inst::Label(_)) { tail = i; }
    }
    let has_ctrl = insts[tail..end].iter().any(|ins| {
        matches!(ins, Inst::Branch { .. } | Inst::Jump(_) | Inst::Ret { .. } | Inst::Exit { .. })
    });
    if has_ctrl { None } else { Some(tail) }
}

fn extract_step(ins: &Inst, var: VReg, ctx: &LoopCtx) -> Option<ValSpec> {
    let Inst::BinOp { op, lhs, rhs, .. } = *ins else { return None; };
    let other = match op {
        IrBinOp::Add if lhs == var => rhs,
        IrBinOp::Add if rhs == var => lhs,
        IrBinOp::Sub if lhs == var => {
            return ctx.consts.get(&rhs).map(|&c| ValSpec::Const(c.wrapping_neg()));
        }
        _ => return None,
    };
    if ctx.loop_defs.contains(&other) { return None; }
    Some(ctx.consts.get(&other).map_or(ValSpec::Reg(other), |&c| ValSpec::Const(c)))
}

fn find_init_before(insts: &[Inst], var: VReg, ctx: &LoopCtx) -> Option<ValSpec> {
    if insts[ctx.end + 1..].iter().any(|i| inst_def(i) == Some(var)) { return None; }
    let mut init = None;
    for ins in &insts[..ctx.start] {
        if inst_def(ins) != Some(var) { continue; }
        if init.is_some() { return None; }
        init = match *ins {
            Inst::ConstInt { val, .. } => Some(ValSpec::Const(val)),
            Inst::Mov { src, .. } => {
                if let Some(&c) = ctx.consts.get(&src) { Some(ValSpec::Const(c)) }
                else if ctx.defs.get(&src).copied().unwrap_or(0) == 1 { Some(ValSpec::Reg(src)) }
                else { return None; }
            }
            _ => return None,
        };
    }
    init
}

fn match_iv_at(insts: &[Inst], pos: usize, ctx: &LoopCtx) -> Option<IvInfo> {
    let d = inst_def(&insts[pos])?;
    if ctx.in_loop_defs.get(&d).copied().unwrap_or(0) != 1 { return None; }
    let (step, helper_pos) = if let Some(s) = extract_step(&insts[pos], d, ctx) {
        (s, None)
    } else if let Inst::Mov { src, .. } = insts[pos] {
        if pos == 0 || ctx.defs.get(&src).copied().unwrap_or(0) != 1 { return None; }
        let prev = &insts[pos - 1];
        if inst_def(prev) != Some(src) { return None; }
        (extract_step(prev, d, ctx)?, Some(pos - 1))
    } else {
        return None;
    };
    let init = find_init_before(insts, d, ctx)?;
    Some(IvInfo { var: d, init, step, update_pos: pos, helper_pos })
}

fn has_intervening_use(insts: &[Inst], iv1: &IvInfo, iv2: &IvInfo, end: usize) -> bool {
    let lo = iv1.update_pos.min(iv2.update_pos) + 1;
    let mut uses = Vec::new();
    for (idx, ins) in insts.iter().enumerate().take(end).skip(lo) {
        if idx == iv1.update_pos || idx == iv2.update_pos
            || iv1.helper_pos == Some(idx) || iv2.helper_pos == Some(idx) { continue; }
        uses.clear();
        push_uses(ins, &mut uses);
        if uses.contains(&iv1.var) || uses.contains(&iv2.var) { return true; }
    }
    false
}

fn eliminate_loop_redundant_ivs(insts: &mut [Inst], start: usize, end: usize) {
    let Some(tail) = loop_tail_start(insts, start, end) else { return; };
    let ctx = build_loop_ctx(insts, start, end);
    let ivs: Vec<IvInfo> = (tail..end).filter_map(|pos| match_iv_at(insts, pos, &ctx)).collect();
    if ivs.len() < 2 { return; }
    let mut replaced: HashSet<VReg> = HashSet::new();
    for i in 0..ivs.len() {
        if replaced.contains(&ivs[i].var) { continue; }
        for j in (i + 1)..ivs.len() {
            if replaced.contains(&ivs[j].var) { continue; }
            if ivs[i].init != ivs[j].init || ivs[i].step != ivs[j].step { continue; }
            if has_intervening_use(insts, &ivs[i], &ivs[j], end) { continue; }
            for (idx, ins) in insts.iter_mut().enumerate().skip(start) {
                if idx == ivs[j].update_pos || ivs[j].helper_pos == Some(idx) { continue; }
                rewrite_uses(ins, |v| if v == ivs[j].var { ivs[i].var } else { v });
            }
            replaced.insert(ivs[j].var);
        }
    }
}

pub fn eliminate_redundant_ivs(func: &mut IrFunc) {
    let loops = find_inner_loops(&func.insts);
    let mut done = HashSet::<LabelId>::new();
    for (start, end) in loops {
        if let Inst::Label(hdr) = func.insts[start] {
            if done.insert(hdr) {
                eliminate_loop_redundant_ivs(&mut func.insts, start, end);
            }
        }
    }
}
