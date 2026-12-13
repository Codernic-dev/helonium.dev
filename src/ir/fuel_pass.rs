// SPDX-License-Identifier: Apache-2.0

use std::collections::HashSet;

use crate::rt::RtOp;

use super::module::{IrFunc, IrModule};
use super::types::{Inst, LabelId, VReg};

fn alloc_vreg(f: &mut IrFunc) -> VReg {
    let r = VReg(f.vreg_count);
    f.vreg_count += 1;
    r
}

fn alloc_label(f: &mut IrFunc) -> LabelId {
    let l = LabelId(f.label_count);
    f.label_count += 1;
    l
}

fn push_fuel_check(f: &mut IrFunc, out: &mut Vec<Inst>, cost: i64, trap_lbl: LabelId) {
    let c = alloc_vreg(f);
    let ok = alloc_vreg(f);
    let cont = alloc_label(f);
    out.push(Inst::ConstInt { dst: c, val: cost });
    out.push(Inst::RtCall {
        op: RtOp::PluginFuelTick as u32,
        args: vec![c],
        ret_slots: 1,
        dst: Some(ok),
    });
    out.push(Inst::Branch { cond: ok, then_lbl: cont, else_lbl: trap_lbl });
    out.push(Inst::Label(cont));
}

fn needs_backedge_check(inst: &Inst, seen_labels: &HashSet<u32>) -> bool {
    match inst {
        Inst::Jump(lbl) => seen_labels.contains(&lbl.0),
        Inst::Branch { then_lbl, else_lbl, .. } => {
            seen_labels.contains(&then_lbl.0) || seen_labels.contains(&else_lbl.0)
        }
        _ => false,
    }
}

fn emit_trap_epilogue(f: &mut IrFunc, out: &mut Vec<Inst>, trap_lbl: LabelId, returns_val: bool) {
    out.push(Inst::Label(trap_lbl));
    if returns_val {
        let z = alloc_vreg(f);
        out.push(Inst::ConstInt { dst: z, val: 0 });
        out.push(Inst::Ret { val: Some(z) });
    } else {
        out.push(Inst::Ret { val: None });
    }
}

fn instrument_fn_fuel(f: &mut IrFunc) {
    let orig = std::mem::take(&mut f.insts);
    let returns_val = orig.iter().any(|i| matches!(i, Inst::Ret { val: Some(_) }));
    let trap_lbl = alloc_label(f);
    let mut seen_labels: HashSet<u32> = HashSet::new();
    let mut out = Vec::with_capacity(orig.len() * 2 + 16);

    push_fuel_check(f, &mut out, 1, trap_lbl);
    for inst in orig {
        if let Inst::Label(l) = inst {
            seen_labels.insert(l.0);
            out.push(Inst::Label(l));
            continue;
        }
        if let Inst::Exit { code } = inst {
            out.push(Inst::RtCall { op: RtOp::PluginGuestExit as u32, args: vec![code], ret_slots: 0, dst: None });
            out.push(Inst::Jump(trap_lbl));
            continue;
        }
        if needs_backedge_check(&inst, &seen_labels) {
            push_fuel_check(f, &mut out, 1, trap_lbl);
        }
        let is_call = matches!(inst, Inst::Call { .. } | Inst::CallIndirect { .. } | Inst::RtCall { .. });
        out.push(inst);
        if is_call {
            push_fuel_check(f, &mut out, 0, trap_lbl);
        }
    }
    emit_trap_epilogue(f, &mut out, trap_lbl, returns_val);
    f.insts = out;
}

pub fn instrument_module_fuel(ir_mod: &mut IrModule) {
    ir_mod.uses_rt = true;
    for f in &mut ir_mod.funcs {
        instrument_fn_fuel(f);
    }
}
