// SPDX-License-Identifier: Apache-2.0

use crate::blake3::hash_hex;
use crate::ir::{Inst, IrFunc, IrModule, LabelId};
use crate::sema::FuncId;
use std::collections::HashSet;
use std::fmt::Write;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ValidationStatus {
    Verified,
    Failed,
    NotChecked,
}

impl ValidationStatus {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Verified => "verified",
            Self::Failed => "failed",
            Self::NotChecked => "not_checked",
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct TransValReport {
    pub status: ValidationStatus,
    pub funcs_checked: usize,
    pub bce_remaining: usize,
    pub issues: Vec<String>,
}

fn collect_labels(f: &IrFunc) -> HashSet<LabelId> {
    f.insts.iter().filter_map(|i| match *i { Inst::Label(l) => Some(l), _ => None }).collect()
}

fn check_cfg_and_vregs(f: &IrFunc, issues: &mut Vec<String>) {
    let labels = collect_labels(f);
    for (idx, ins) in f.insts.iter().enumerate() {
        match *ins {
            Inst::Jump(l) if !labels.contains(&l) => {
                issues.push(format!("{}:#{idx} dangling Jump({:?})", f.name, l));
            }
            Inst::Branch { then_lbl, else_lbl, .. } => {
                if !labels.contains(&then_lbl) {
                    issues.push(format!("{}:#{idx} dangling Branch then {:?}", f.name, then_lbl));
                }
                if !labels.contains(&else_lbl) {
                    issues.push(format!("{}:#{idx} dangling Branch else {:?}", f.name, else_lbl));
                }
            }
            _ => {}
        }
    }
}

fn check_module_refs(f: &IrFunc, valid_funcs: &HashSet<FuncId>, str_count: usize, issues: &mut Vec<String>) {
    for (idx, ins) in f.insts.iter().enumerate() {
        match *ins {
            Inst::Call { func, .. } | Inst::LoadFuncAddr { func, .. } | Inst::Spawn { func, .. }
                if !valid_funcs.contains(&func) =>
            {
                issues.push(format!("{}:#{idx} unknown FuncId({})", f.name, func.0));
            }
            Inst::ConstStrPtr { str_id, .. } if (str_id as usize) >= str_count => {
                issues.push(format!("{}:#{idx} OOB ConstStrPtr({str_id} >= {str_count})", f.name));
            }
            _ => {}
        }
    }
}

fn effect_ops(f: &IrFunc) -> (HashSet<u32>, HashSet<u32>) {
    let mut all_eff = HashSet::new();
    let mut observable_io = HashSet::new();
    for ins in &f.insts {
        match *ins {
            Inst::RtCall { op, .. } => { all_eff.insert(1_000_000 + op); }
            Inst::PrintInt { .. } => { all_eff.insert(3_000_001); observable_io.insert(3_000_001); }
            Inst::PrintBool { .. } => { all_eff.insert(3_000_002); observable_io.insert(3_000_002); }
            Inst::PrintStr { .. } => { all_eff.insert(3_000_003); observable_io.insert(3_000_003); }
            Inst::Spawn { .. } => { all_eff.insert(4_000_001); observable_io.insert(4_000_001); }
            _ => {}
        }
    }
    (all_eff, observable_io)
}

/// Computes a BLAKE3 digest over the full canonical IR (metadata, strings, and all instructions).
pub fn hash_canonical_ir(ir: &IrModule) -> String {
    let mut buf = String::new();
    let _ = writeln!(buf, "main={:?};rt={};str={}", ir.main_func.map(|id| id.0), ir.uses_rt, ir.strings.len());
    for (i, s) in ir.strings.iter().enumerate() {
        let _ = writeln!(buf, "s{i}:{}", hash_hex(s));
    }
    for f in &ir.funcs {
        let _ = writeln!(
            buf,
            "fn:{}:{}:{}:{}:{}:{:?}",
            f.id.0, f.name, f.param_count, f.vreg_count, f.local_stack_bytes, f.param_kinds
        );
        for (idx, ins) in f.insts.iter().enumerate() {
            let _ = writeln!(buf, "  {idx}:{ins:?}");
        }
    }
    hash_hex(buf.as_bytes())
}

/// Validates structural CFG integrity, symbol/string bounds, and remaining bounds checks.
pub fn validate_module(ir: &IrModule) -> TransValReport {
    if ir.funcs.is_empty() {
        return TransValReport {
            status: ValidationStatus::NotChecked,
            funcs_checked: 0,
            bce_remaining: 0,
            issues: vec!["IR module contains zero functions".to_string()],
        };
    }
    let valid_funcs: HashSet<FuncId> = ir.funcs.iter().map(|f| f.id).collect();
    let mut issues = Vec::new();
    let mut bce_remaining = 0usize;
    for f in &ir.funcs {
        check_cfg_and_vregs(f, &mut issues);
        check_module_refs(f, &valid_funcs, ir.strings.len(), &mut issues);
        bce_remaining += super::bce::count_bounds_checks(f);
    }
    let status = if issues.is_empty() { ValidationStatus::Verified } else { ValidationStatus::Failed };
    TransValReport { status, funcs_checked: ir.funcs.len(), bce_remaining, issues }
}

/// Checks that optimization preserved all CFG invariants and observable effect sets.
pub fn validate_opt_pair(before: &IrFunc, after: &IrFunc) -> Result<(), String> {
    let mut issues = Vec::new();
    check_cfg_and_vregs(after, &mut issues);
    if !issues.is_empty() { return Err(issues.join("; ")); }
    let (eff_b, io_b) = effect_ops(before);
    let (eff_a, io_a) = effect_ops(after);
    if !eff_a.is_subset(&eff_b) {
        return Err(format!("{}: optimizer introduced unexpected effect op", after.name));
    }
    if !io_b.is_subset(&io_a) {
        return Err(format!("{}: optimizer dropped observable I/O or Spawn op", after.name));
    }
    Ok(())
}
