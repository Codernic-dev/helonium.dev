// SPDX-License-Identifier: Apache-2.0

use super::fast_hash::FastMap;

use super::cfg::{build_blocks, BasicBlock};
use super::func_attrs::FuncSummaries;
use super::func_ret_domain::{is_slice_param, refine_edge, CondExpr, RetState};
use super::func_ret_step::step_inst;
use super::func_ret_sym::join_ret_state;
use super::stack_alias::StackAliasInfo;
use crate::ir::{Inst, IrFunc, VReg};

#[derive(Copy, Clone, Debug, PartialEq, Eq)]
pub(super) struct RetSummary {
    pub nonneg: bool,
    pub lt_arg: u64,
    pub lt_slice_len: u64,
}

impl RetSummary {
    pub const ZERO: Self = Self { nonneg: false, lt_arg: 0, lt_slice_len: 0 };
}

fn push_edge(
    next_b: usize, st: RetState, in_states: &mut [Option<RetState>],
    visits: &[u32], work: &mut Vec<usize>,
) {
    match &mut in_states[next_b] {
        None => { in_states[next_b] = Some(st); work.push(next_b); }
        Some(cur) => if join_ret_state(cur, &st, visits[next_b] >= 2) { work.push(next_b); }
    }
}

fn run_block(
    blk: &BasicBlock, func: &IrFunc, alias: &StackAliasInfo, summaries: &FuncSummaries,
    in_st: &RetState,
) -> (RetState, FastMap<VReg, CondExpr>, bool, RetSummary) {
    let track_conds = blk.end > blk.start && matches!(func.insts[blk.end - 1], Inst::Branch { .. });
    let (mut st, mut conds) = (in_st.clone(), FastMap::default());
    let (mut seen_ret, mut ret) = (false, RetSummary { nonneg: true, lt_arg: u64::MAX, lt_slice_len: u64::MAX });
    for inst in &func.insts[blk.start..blk.end] {
        if let Inst::Ret { val } = *inst {
            let Some(v) = val else { return (st, conds, seen_ret, RetSummary::ZERO); };
            seen_ret = true;
            if st.get(v).lo < 0 { ret.nonneg = false; }
            let (lt_p, lt_s) = st.eff_lt(v);
            ret.lt_arg &= lt_p;
            ret.lt_slice_len &= lt_s;
        } else {
            step_inst(inst, alias, summaries, &mut st, track_conds.then_some(&mut conds));
        }
    }
    (st, conds, seen_ret, ret)
}

fn init_acc(func: &IrFunc) -> RetSummary {
    let (mut lt_arg, mut lt_slice_len) = (0u64, 0u64);
    for k in 0..(func.param_count as usize).min(64) {
        if is_slice_param(func, VReg(k as u32)) { lt_slice_len |= 1u64 << k; } else { lt_arg |= 1u64 << k; }
    }
    RetSummary { nonneg: true, lt_arg, lt_slice_len }
}

pub(super) fn func_ret_summary(
    func: &IrFunc, alias: &StackAliasInfo, summaries: &FuncSummaries,
) -> RetSummary {
    if !func.insts.iter().any(|i| matches!(i, Inst::Ret { val: Some(_) })) {
        return RetSummary::ZERO;
    }
    let blocks = build_blocks(&func.insts);
    if blocks.is_empty() { return RetSummary::ZERO; }
    let mut in_states: Vec<Option<RetState>> = vec![None; blocks.len()];
    let mut visits = vec![0u32; blocks.len()];
    in_states[0] = Some(RetState::for_func(func));
    let (mut work, mut seen_ret, mut steps, mut acc) = (vec![0usize], false, 0usize, init_acc(func));
    let max_steps = blocks.len() * 6 + 16;
    while let Some(bi) = work.pop() {
        steps += 1;
        if steps > max_steps { return RetSummary::ZERO; }
        visits[bi] += 1;
        let Some(in_st) = in_states[bi].clone() else { continue; };
        let (out_st, conds, blk_ret, b_sum) = run_block(&blocks[bi], func, alias, summaries, &in_st);
        seen_ret |= blk_ret;
        acc.nonneg &= b_sum.nonneg; acc.lt_arg &= b_sum.lt_arg; acc.lt_slice_len &= b_sum.lt_slice_len;
        if !acc.nonneg && acc.lt_arg == 0 && acc.lt_slice_len == 0 { return acc; }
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
    if seen_ret { acc } else { RetSummary::ZERO }
}
