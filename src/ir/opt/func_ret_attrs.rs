// SPDX-License-Identifier: Apache-2.0

use std::collections::HashMap;

use super::cfg::{build_blocks, inst_def, BasicBlock};
use super::func_attrs::{call_returns_nonneg, FuncSummaries};
use super::func_ret_domain::{is_nonneg_rt_op, is_slice_param, refine_edge, CondExpr, Iv, RetState};
use super::stack_alias::{canon_stack_addr, StackAliasInfo};
use crate::ir::{Inst, IrBinOp, IrFunc, IrUnOp, ScalarKind, VReg};

fn step_binop(op: IrBinOp, a: Iv, b: Iv) -> Iv {
    match op {
        IrBinOp::Add => a.add(b),
        IrBinOp::Sub => a.sub(b),
        IrBinOp::Mul => a.mul(b),
        IrBinOp::Div => a.div(b),
        IrBinOp::Rem => a.rem(b),
        IrBinOp::Eq | IrBinOp::Ne | IrBinOp::Lt | IrBinOp::Le | IrBinOp::Gt | IrBinOp::Ge => {
            Iv { lo: 0, hi: 1 }
        }
    }
}

fn step_cast(st: &RetState, src: VReg, kind: ScalarKind) -> Iv {
    match kind {
        ScalarKind::U8 => st.get(src).meet(Iv { lo: 0, hi: 255 }).unwrap_or(Iv { lo: 0, hi: 255 }),
        ScalarKind::U32 => {
            let u32_iv = Iv { lo: 0, hi: u32::MAX as i64 };
            st.get(src).meet(u32_iv).unwrap_or(u32_iv)
        }
        ScalarKind::I64 => st.get(src),
        _ => Iv::TOP,
    }
}

fn record_binop_cond(op: IrBinOp, dst: VReg, lhs: VReg, rhs: VReg, conds: &mut HashMap<VReg, CondExpr>) {
    match op {
        IrBinOp::Lt | IrBinOp::Le | IrBinOp::Gt | IrBinOp::Ge | IrBinOp::Eq | IrBinOp::Ne => {
            conds.insert(dst, CondExpr::Cmp(op, lhs, rhs));
        }
        IrBinOp::Mul if conds.contains_key(&lhs) && conds.contains_key(&rhs) => {
            conds.insert(dst, CondExpr::And(lhs, rhs));
        }
        IrBinOp::Add if conds.contains_key(&lhs) && conds.contains_key(&rhs) => {
            conds.insert(dst, CondExpr::Or(lhs, rhs));
        }
        _ => {}
    }
}

fn step_mem_inst(inst: &Inst, func: &IrFunc, alias: &StackAliasInfo, st: &mut RetState) -> bool {
    match *inst {
        Inst::Load64 { dst, addr, offset } => {
            let iv = if offset == 8 && is_slice_param(func, addr) { Iv::NONNEG }
            else if let Some(key) = canon_stack_addr(addr, offset as i64, alias) {
                st.slots.get(&key).copied().unwrap_or(Iv::TOP)
            } else { Iv::TOP };
            st.set(dst, iv);
            true
        }
        Inst::Store64 { src, addr, offset } => {
            if let Some(key) = canon_stack_addr(addr, offset as i64, alias) {
                let iv = st.get(src);
                if iv.is_top() { st.slots.remove(&key); } else { st.slots.insert(key, iv); }
            }
            true
        }
        _ => false,
    }
}

fn step_inst(
    inst: &Inst, func: &IrFunc, alias: &StackAliasInfo, summaries: &FuncSummaries,
    st: &mut RetState, conds: &mut HashMap<VReg, CondExpr>,
) {
    if let Some(d) = inst_def(inst) { conds.retain(|&k, v| k != d && !v.uses(d)); }
    if step_mem_inst(inst, func, alias, st) { return; }
    match *inst {
        Inst::ConstInt { dst, val } => st.set(dst, Iv::exact(val)),
        Inst::Mov { dst, src } => {
            st.set(dst, st.get(src));
            if let Some(&ce) = conds.get(&src) { conds.insert(dst, ce); }
        }
        Inst::IntCast { dst, src, kind } => st.set(dst, step_cast(st, src, kind)),
        Inst::UnOp { op, dst, src } => {
            st.set(dst, if op == IrUnOp::Not { Iv { lo: 0, hi: 1 } } else { st.get(src).neg() });
            if op == IrUnOp::Not && conds.contains_key(&src) { conds.insert(dst, CondExpr::Not(src)); }
        }
        Inst::BinOp { op, dst, lhs, rhs } => {
            st.set(dst, step_binop(op, st.get(lhs), st.get(rhs)));
            record_binop_cond(op, dst, lhs, rhs, conds);
        }
        Inst::Call { dst: Some(d), func: callee, .. } => {
            st.set(d, if call_returns_nonneg(callee, summaries) { Iv::NONNEG } else { Iv::TOP });
        }
        Inst::RtCall { op, dst: Some(d), .. } => {
            st.set(d, if is_nonneg_rt_op(op) { Iv::NONNEG } else { Iv::TOP });
        }
        _ => if let Some(d) = inst_def(inst) { st.set(d, Iv::TOP); },
    }
}

fn push_edge(
    next_b: usize, st: RetState, in_states: &mut [Option<RetState>],
    visits: &[u32], work: &mut Vec<usize>,
) {
    match &mut in_states[next_b] {
        None => { in_states[next_b] = Some(st); work.push(next_b); }
        Some(cur) => if cur.join_from(&st, visits[next_b] >= 2) { work.push(next_b); }
    }
}

fn run_block(
    blk: &BasicBlock, func: &IrFunc, alias: &StackAliasInfo, summaries: &FuncSummaries,
    in_st: &RetState,
) -> (RetState, HashMap<VReg, CondExpr>, bool, bool) {
    let (mut st, mut conds) = (in_st.clone(), HashMap::new());
    let (mut seen_ret, mut ok) = (false, true);
    for inst in &func.insts[blk.start..blk.end] {
        if let Inst::Ret { val } = *inst {
            let Some(v) = val else { return (st, conds, seen_ret, false); };
            seen_ret = true;
            if st.get(v).lo < 0 { ok = false; }
        } else {
            step_inst(inst, func, alias, summaries, &mut st, &mut conds);
        }
    }
    (st, conds, seen_ret, ok)
}

pub(super) fn func_returns_nonneg(
    func: &IrFunc, alias: &StackAliasInfo, summaries: &FuncSummaries,
) -> bool {
    let blocks = build_blocks(&func.insts);
    if blocks.is_empty() { return false; }
    let mut in_states: Vec<Option<RetState>> = vec![None; blocks.len()];
    let mut visits = vec![0u32; blocks.len()];
    in_states[0] = Some(RetState::default());
    let (mut work, mut seen_ret, mut steps) = (vec![0usize], false, 0usize);
    let max_steps = blocks.len() * 6 + 16;
    while let Some(bi) = work.pop() {
        steps += 1;
        if steps > max_steps { return false; }
        visits[bi] += 1;
        let Some(in_st) = in_states[bi].clone() else { continue; };
        let (out_st, conds, blk_ret, ok) = run_block(&blocks[bi], func, alias, summaries, &in_st);
        if !ok { return false; }
        seen_ret |= blk_ret;
        if let Inst::Branch { cond, then_lbl, else_lbl } = func.insts[blocks[bi].end - 1] {
            if then_lbl != else_lbl && blocks[bi].succs.len() == 2 {
                for &succ in &blocks[bi].succs {
                    let truth = matches!(func.insts[blocks[succ].start], Inst::Label(l) if l == then_lbl);
                    let mut est = out_st.clone();
                    if refine_edge(&mut est, cond, truth, &conds, 0) {
                        push_edge(succ, est, &mut in_states, &visits, &mut work);
                    }
                }
                continue;
            }
        }
        for &succ in &blocks[bi].succs { push_edge(succ, out_st.clone(), &mut in_states, &visits, &mut work); }
    }
    seen_ret
}
