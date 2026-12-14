// SPDX-License-Identifier: Apache-2.0

use std::collections::HashMap;

use super::cfg::mutates_memory;
use super::func_param_attrs::scan_param_uses;
use super::func_ret_attrs::func_returns_nonneg;
use super::stack_alias::{build_stack_alias_info, count_global_defs, is_non_escaped_addr, StackAliasInfo};
use crate::ir::{FuncId, Inst, IrFunc, IrModule};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct FuncSummary {
    pub is_pure: bool,
    pub writes_mem: bool,
    pub readonly_args: u64,
    pub nocapture_args: u64,
    pub returns_nonneg: bool,
}

impl FuncSummary {
    pub const fn unknown() -> Self {
        Self { is_pure: false, writes_mem: true, readonly_args: 0, nocapture_args: 0, returns_nonneg: false }
    }
}

pub type FuncSummaries = HashMap<FuncId, FuncSummary>;

struct LocalEffects {
    writes_non_local: bool,
    reads_non_local: bool,
    callees: Vec<FuncId>,
    local_nocap: u64,
    local_ro: u64,
    param_calls: Vec<(FuncId, usize, u64)>,
    alias: StackAliasInfo,
    has_ret_val: bool,
}

pub fn call_returns_nonneg(func: FuncId, summaries: &FuncSummaries) -> bool {
    summaries.get(&func).copied().unwrap_or_else(FuncSummary::unknown).returns_nonneg
}

pub fn call_writes_mem(func: FuncId, summaries: &FuncSummaries) -> bool {
    summaries.get(&func).copied().unwrap_or_else(FuncSummary::unknown).writes_mem
}

pub fn call_is_pure(func: FuncId, summaries: &FuncSummaries) -> bool {
    summaries.get(&func).copied().unwrap_or_else(FuncSummary::unknown).is_pure
}

pub fn call_arg_is_nocapture(func: FuncId, arg_idx: usize, summaries: &FuncSummaries) -> bool {
    arg_idx < 64
        && (summaries.get(&func).copied().unwrap_or_else(FuncSummary::unknown).nocapture_args
            & (1u64 << arg_idx))
            != 0
}

pub fn call_arg_is_readonly(func: FuncId, arg_idx: usize, summaries: &FuncSummaries) -> bool {
    arg_idx < 64
        && (summaries.get(&func).copied().unwrap_or_else(FuncSummary::unknown).readonly_args
            & (1u64 << arg_idx))
            != 0
}

fn record_inst_effect(inst: &Inst, alias: &StackAliasInfo, eff: &mut LocalEffects) {
    match *inst {
        Inst::Store64 { addr, .. } | Inst::StoreElem { ptr: addr, .. } => {
            if is_non_escaped_addr(addr, alias).is_none() {
                eff.writes_non_local = true;
            }
        }
        Inst::Load64 { addr, .. } | Inst::LoadElem { ptr: addr, .. } => {
            if is_non_escaped_addr(addr, alias).is_none() {
                eff.reads_non_local = true;
            }
        }
        Inst::Call { func: callee, .. } => eff.callees.push(callee),
        Inst::SimdOp { .. } => {
            eff.reads_non_local = true;
            if mutates_memory(inst) {
                eff.writes_non_local = true;
            }
        }
        Inst::CallIndirect { .. }
        | Inst::RtCall { .. }
        | Inst::Spawn { .. }
        | Inst::PrintInt { .. }
        | Inst::PrintBool { .. }
        | Inst::PrintStr { .. }
        | Inst::Exit { .. } => {
            eff.writes_non_local = true;
            eff.reads_non_local = true;
        }
        _ => {}
    }
}

fn scan_local_effects(func: &IrFunc) -> LocalEffects {
    let global_defs = count_global_defs(&func.insts);
    let alias = build_stack_alias_info(&func.insts, &global_defs);
    let (local_nocap, local_ro, param_calls) = scan_param_uses(func);
    let has_ret_val = func.insts.iter().any(|i| matches!(i, Inst::Ret { val: Some(_) }));
    let mut eff = LocalEffects {
        writes_non_local: false,
        reads_non_local: false,
        callees: Vec::new(),
        local_nocap,
        local_ro,
        param_calls,
        alias: StackAliasInfo { stack_regs: HashMap::new(), escaped_bases: Default::default(), all_bases: Vec::new(), consts: HashMap::new() },
        has_ret_val,
    };
    for inst in &func.insts {
        record_inst_effect(inst, &alias, &mut eff);
    }
    eff.alias = alias;
    eff
}

fn step_summary(
    func: &IrFunc, eff: &LocalEffects, summaries: &FuncSummaries, check_ret: bool,
) -> FuncSummary {
    let writes_mem = eff.writes_non_local
        || eff.callees.iter().any(|&c| call_writes_mem(c, summaries));
    let is_pure = !writes_mem
        && !eff.reads_non_local
        && eff.callees.iter().all(|&c| call_is_pure(c, summaries));
    let (mut nocapture_args, mut readonly_args) = (eff.local_nocap, eff.local_ro);
    for &(callee, arg_idx, mask) in &eff.param_calls {
        if !call_arg_is_nocapture(callee, arg_idx, summaries) { nocapture_args &= !mask; }
        if !call_arg_is_readonly(callee, arg_idx, summaries) { readonly_args &= !mask; }
    }
    let prev_ret = summaries.get(&func.id).is_some_and(|s| s.returns_nonneg);
    let returns_nonneg = prev_ret && (!check_ret || func_returns_nonneg(func, &eff.alias, summaries));
    FuncSummary { is_pure, writes_mem, readonly_args: readonly_args & nocapture_args, nocapture_args, returns_nonneg }
}

pub fn summarize_module(ir: &IrModule) -> FuncSummaries {
    let effects: Vec<(FuncId, LocalEffects)> = ir.funcs.iter().map(|f| (f.id, scan_local_effects(f))).collect();
    let mut summaries: FuncSummaries = HashMap::with_capacity(effects.len());
    for (id, eff) in &effects {
        let writes_mem = eff.writes_non_local;
        let is_pure = !writes_mem && !eff.reads_non_local;
        summaries.insert(*id, FuncSummary {
            is_pure, writes_mem, readonly_args: eff.local_ro, nocapture_args: eff.local_nocap,
            returns_nonneg: eff.has_ret_val,
        });
    }
    let mut check_ret = true;
    for _ in 0..=effects.len() {
        let (mut changed, mut ret_flipped) = (false, false);
        for (func, (id, eff)) in ir.funcs.iter().zip(&effects) {
            let prev = summaries[id];
            let next = step_summary(func, eff, &summaries, check_ret);
            if next != prev {
                if prev.returns_nonneg && !next.returns_nonneg { ret_flipped = true; }
                summaries.insert(*id, next);
                changed = true;
            }
        }
        check_ret = ret_flipped;
        if !changed { break; }
    }
    summaries
}
