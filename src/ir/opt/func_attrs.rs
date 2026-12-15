// SPDX-License-Identifier: Apache-2.0

use std::collections::HashMap;

use super::cfg::mutates_memory;
use super::func_param_attrs::scan_param_uses;
use super::func_ret_attrs::{func_ret_summary, RetSummary};
use super::func_ret_domain::is_slice_param;
use super::stack_alias::{build_stack_alias_info, count_global_defs, is_non_escaped_addr, StackAliasInfo};
use crate::ir::{FuncId, Inst, IrFunc, IrModule, VReg};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct FuncSummary {
    pub is_pure: bool,
    pub writes_mem: bool,
    pub readonly_args: u64,
    pub nocapture_args: u64,
    pub returns_nonneg: bool,
    pub returns_lt_arg: u64,
    pub returns_lt_slice_len: u64,
}

impl FuncSummary {
    pub const fn unknown() -> Self {
        Self {
            is_pure: false, writes_mem: true, readonly_args: 0, nocapture_args: 0,
            returns_nonneg: false, returns_lt_arg: 0, returns_lt_slice_len: 0,
        }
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

fn has_arg_bit(mask: u64, arg_idx: usize) -> bool {
    arg_idx < 64 && (mask & (1u64 << arg_idx)) != 0
}

pub fn call_arg_is_nocapture(func: FuncId, arg_idx: usize, summaries: &FuncSummaries) -> bool {
    has_arg_bit(summaries.get(&func).copied().unwrap_or_else(FuncSummary::unknown).nocapture_args, arg_idx)
}

pub fn call_arg_is_readonly(func: FuncId, arg_idx: usize, summaries: &FuncSummaries) -> bool {
    has_arg_bit(summaries.get(&func).copied().unwrap_or_else(FuncSummary::unknown).readonly_args, arg_idx)
}

pub fn call_returns_lt_arg(func: FuncId, arg_idx: usize, summaries: &FuncSummaries) -> bool {
    has_arg_bit(summaries.get(&func).copied().unwrap_or_else(FuncSummary::unknown).returns_lt_arg, arg_idx)
}

pub fn call_returns_lt_slice_len(func: FuncId, arg_idx: usize, summaries: &FuncSummaries) -> bool {
    has_arg_bit(summaries.get(&func).copied().unwrap_or_else(FuncSummary::unknown).returns_lt_slice_len, arg_idx)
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

fn init_ret_masks(func: &IrFunc) -> (u64, u64) {
    let (mut arg_m, mut slice_m) = (0u64, 0u64);
    for k in 0..(func.param_count as usize).min(64) {
        if is_slice_param(func, VReg(k as u32)) { slice_m |= 1u64 << k; } else { arg_m |= 1u64 << k; }
    }
    (arg_m, slice_m)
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
    let prev = summaries[&func.id];
    let has_any = prev.returns_nonneg || prev.returns_lt_arg != 0 || prev.returns_lt_slice_len != 0;
    let ret = if check_ret && has_any {
        func_ret_summary(func, &eff.alias, summaries)
    } else {
        RetSummary { nonneg: prev.returns_nonneg, lt_arg: prev.returns_lt_arg, lt_slice_len: prev.returns_lt_slice_len }
    };
    FuncSummary {
        is_pure, writes_mem, readonly_args: readonly_args & nocapture_args, nocapture_args,
        returns_nonneg: prev.returns_nonneg && ret.nonneg,
        returns_lt_arg: prev.returns_lt_arg & ret.lt_arg,
        returns_lt_slice_len: prev.returns_lt_slice_len & ret.lt_slice_len,
    }
}

pub fn summarize_module(ir: &IrModule) -> FuncSummaries {
    let effects: Vec<(FuncId, LocalEffects)> = ir.funcs.iter().map(|f| (f.id, scan_local_effects(f))).collect();
    let mut summaries: FuncSummaries = HashMap::with_capacity(effects.len());
    for (func, (id, eff)) in ir.funcs.iter().zip(&effects) {
        let writes_mem = eff.writes_non_local;
        let is_pure = !writes_mem && !eff.reads_non_local;
        let (returns_lt_arg, returns_lt_slice_len) = if eff.has_ret_val { init_ret_masks(func) } else { (0, 0) };
        summaries.insert(*id, FuncSummary {
            is_pure, writes_mem, readonly_args: eff.local_ro, nocapture_args: eff.local_nocap,
            returns_nonneg: eff.has_ret_val, returns_lt_arg, returns_lt_slice_len,
        });
    }
    let mut check_ret = true;
    for _ in 0..=(effects.len() * 8 + 8) {
        let (mut changed, mut ret_flipped) = (false, false);
        for (func, (id, eff)) in ir.funcs.iter().zip(&effects) {
            let prev = summaries[id];
            let next = step_summary(func, eff, &summaries, check_ret);
            if next != prev {
                if (prev.returns_nonneg && !next.returns_nonneg)
                    || (prev.returns_lt_arg & !next.returns_lt_arg) != 0
                    || (prev.returns_lt_slice_len & !next.returns_lt_slice_len) != 0
                { ret_flipped = true; }
                summaries.insert(*id, next);
                changed = true;
            }
        }
        check_ret = ret_flipped;
        if !changed { break; }
    }
    summaries
}
