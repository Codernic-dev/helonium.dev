// SPDX-License-Identifier: Apache-2.0

use std::collections::HashMap;

use super::cfg::mutates_memory;
use super::stack_alias::{build_stack_alias_info, count_global_defs, is_non_escaped_addr, StackAliasInfo};
use crate::ir::{FuncId, Inst, IrFunc, IrModule};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct FuncSummary {
    pub is_pure: bool,
    pub writes_mem: bool,
}

impl FuncSummary {
    pub const fn unknown() -> Self {
        Self { is_pure: false, writes_mem: true }
    }
}

pub type FuncSummaries = HashMap<FuncId, FuncSummary>;

struct LocalEffects {
    writes_non_local: bool,
    reads_non_local: bool,
    callees: Vec<FuncId>,
}

pub fn call_writes_mem(func: FuncId, summaries: &FuncSummaries) -> bool {
    summaries.get(&func).copied().unwrap_or_else(FuncSummary::unknown).writes_mem
}

pub fn call_is_pure(func: FuncId, summaries: &FuncSummaries) -> bool {
    summaries.get(&func).copied().unwrap_or_else(FuncSummary::unknown).is_pure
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
    let mut eff = LocalEffects {
        writes_non_local: false,
        reads_non_local: false,
        callees: Vec::new(),
    };
    for inst in &func.insts {
        record_inst_effect(inst, &alias, &mut eff);
    }
    eff
}

pub fn summarize_module(ir: &IrModule) -> FuncSummaries {
    let effects: Vec<(FuncId, LocalEffects)> = ir
        .funcs
        .iter()
        .map(|f| (f.id, scan_local_effects(f)))
        .collect();
    let mut summaries: FuncSummaries = HashMap::with_capacity(effects.len());
    for (id, eff) in &effects {
        let writes_mem = eff.writes_non_local;
        let is_pure = !writes_mem && !eff.reads_non_local;
        summaries.insert(*id, FuncSummary { is_pure, writes_mem });
    }
    for _ in 0..=effects.len() {
        let mut changed = false;
        for (id, eff) in &effects {
            let cur = summaries[id];
            let writes_mem = eff.writes_non_local
                || eff.callees.iter().any(|&c| call_writes_mem(c, &summaries));
            let is_pure = !writes_mem
                && !eff.reads_non_local
                && eff.callees.iter().all(|&c| call_is_pure(c, &summaries));
            let next = FuncSummary { is_pure, writes_mem };
            if next != cur {
                summaries.insert(*id, next);
                changed = true;
            }
        }
        if !changed {
            break;
        }
    }
    summaries
}
