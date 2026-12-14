// SPDX-License-Identifier: Apache-2.0

use std::collections::HashMap;

use super::cfg::mutates_memory;
use super::func_param_attrs::scan_param_uses;
use super::stack_alias::{build_stack_alias_info, count_global_defs, is_non_escaped_addr, StackAliasInfo};
use crate::ir::{FuncId, Inst, IrFunc, IrModule};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct FuncSummary {
    pub is_pure: bool,
    pub writes_mem: bool,
    pub readonly_args: u64,
    pub nocapture_args: u64,
}

impl FuncSummary {
    pub const fn unknown() -> Self {
        Self { is_pure: false, writes_mem: true, readonly_args: 0, nocapture_args: 0 }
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
    let mut eff = LocalEffects {
        writes_non_local: false,
        reads_non_local: false,
        callees: Vec::new(),
        local_nocap,
        local_ro,
        param_calls,
    };
    for inst in &func.insts {
        record_inst_effect(inst, &alias, &mut eff);
    }
    eff
}

fn step_summary(eff: &LocalEffects, summaries: &FuncSummaries) -> FuncSummary {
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
    FuncSummary { is_pure, writes_mem, readonly_args: readonly_args & nocapture_args, nocapture_args }
}

pub fn summarize_module(ir: &IrModule) -> FuncSummaries {
    let effects: Vec<(FuncId, LocalEffects)> = ir.funcs.iter().map(|f| (f.id, scan_local_effects(f))).collect();
    let mut summaries: FuncSummaries = HashMap::with_capacity(effects.len());
    for (id, eff) in &effects {
        let writes_mem = eff.writes_non_local;
        let is_pure = !writes_mem && !eff.reads_non_local;
        summaries.insert(*id, FuncSummary {
            is_pure, writes_mem, readonly_args: eff.local_ro, nocapture_args: eff.local_nocap,
        });
    }
    for _ in 0..=effects.len() {
        let mut changed = false;
        for (id, eff) in &effects {
            let next = step_summary(eff, &summaries);
            if next != summaries[id] { summaries.insert(*id, next); changed = true; }
        }
        if !changed { break; }
    }
    summaries
}
