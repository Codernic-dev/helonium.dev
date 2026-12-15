// SPDX-License-Identifier: Apache-2.0

use std::collections::HashSet;

use super::{Inst, IrFunc, IrModule};

/// Verifies structural invariants of a lowered or optimized IR module before codegen/JIT emission.
pub fn verify_ir_module(module: &IrModule) -> Result<(), String> {
    let mut valid_funcs = HashSet::with_capacity(module.funcs.len());
    for f in &module.funcs {
        if !valid_funcs.insert(f.id.0) {
            return Err(format!("IRVerifyError: duplicate FuncId {}", f.id.0));
        }
    }
    if let Some(mf) = module.main_func {
        if !valid_funcs.contains(&mf.0) {
            return Err(format!("IRVerifyError: missing main FuncId {}", mf.0));
        }
    }
    let str_count = module.strings.len();
    for f in &module.funcs {
        verify_func(f, &valid_funcs, str_count)?;
    }
    Ok(())
}

fn verify_func(f: &IrFunc, valid_funcs: &HashSet<u32>, str_count: usize) -> Result<(), String> {
    if f.vreg_count < f.param_count {
        return Err(format!("IRVerifyError: fn `{}` vreg_count < param_count", f.name));
    }
    let mut labels = HashSet::new();
    for inst in &f.insts {
        if let Inst::Label(l) = inst {
            if !labels.insert(l.0) {
                return Err(format!("IRVerifyError: fn `{}` duplicate label L{}", f.name, l.0));
            }
        }
    }
    for inst in &f.insts {
        verify_inst(inst, &f.name, &labels, valid_funcs, str_count)?;
    }
    Ok(())
}

fn verify_inst(
    inst: &Inst,
    fn_name: &str,
    labels: &HashSet<u32>,
    valid_funcs: &HashSet<u32>,
    str_count: usize,
) -> Result<(), String> {
    match *inst {
        Inst::Jump(l) if !labels.contains(&l.0) => {
            Err(format!("IRVerifyError: fn `{fn_name}` jump to missing L{}", l.0))
        }
        Inst::Branch { then_lbl, else_lbl, .. } => {
            if !labels.contains(&then_lbl.0) {
                return Err(format!("IRVerifyError: fn `{fn_name}` missing then L{}", then_lbl.0));
            }
            if !labels.contains(&else_lbl.0) {
                return Err(format!("IRVerifyError: fn `{fn_name}` missing else L{}", else_lbl.0));
            }
            Ok(())
        }
        Inst::Call { func, .. }
        | Inst::CallPair { func, .. }
        | Inst::LoadFuncAddr { func, .. }
        | Inst::Spawn { func, .. }
            if !valid_funcs.contains(&func.0) =>
        {
            Err(format!("IRVerifyError: fn `{fn_name}` calls missing FuncId {}", func.0))
        }
        Inst::ConstStrPtr { str_id, .. } if str_id as usize >= str_count => {
            Err(format!("IRVerifyError: fn `{fn_name}` OOB ConstStrPtr {}", str_id))
        }
        _ => Ok(()),
    }
}
