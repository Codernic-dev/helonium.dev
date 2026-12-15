// SPDX-License-Identifier: Apache-2.0

use super::cfg::{inst_def, rewrite_uses};
use super::fast_hash::FastSet;
use crate::ir::{FuncId, Inst, IrFunc, IrModule, LabelId, VReg};

fn collect_spawn_and_call_targets(ir: &IrModule) -> (FastSet<FuncId>, FastSet<FuncId>) {
    let (mut spawns, mut called) = (FastSet::default(), FastSet::default());
    for f in &ir.funcs {
        for inst in &f.insts {
            match *inst {
                Inst::Spawn { func, .. } | Inst::LoadFuncAddr { func, .. } => { spawns.insert(func); }
                Inst::Call { func, .. } => { called.insert(func); }
                _ => {}
            }
        }
    }
    (spawns, called)
}

fn callee_eligible(caller: &IrFunc, callee: &IrFunc, arg_len: usize, spawns: &FastSet<FuncId>) -> bool {
    if callee.id == caller.id || callee.is_main || spawns.contains(&callee.id) { return false; }
    if callee.insts.is_empty() || callee.insts.len() > 28 { return false; }
    if callee.param_count as usize != arg_len { return false; }
    for inst in &callee.insts {
        if let Inst::Call { func, .. } = inst {
            if *func == callee.id || *func == caller.id { return false; }
        }
    }
    true
}

fn remap_inst(inst: &mut Inst, voff: u32, loff: u32, soff: u32) {
    let mv = |v: &mut VReg| v.0 += voff;
    let ml = |l: &mut LabelId| l.0 += loff;
    rewrite_uses(inst, |v| VReg(v.0 + voff));
    match inst {
        Inst::ConstInt { dst, .. } | Inst::ConstStrPtr { dst, .. } | Inst::Mov { dst, .. }
        | Inst::Load64 { dst, .. } | Inst::BinOp { dst, .. } | Inst::UnOp { dst, .. }
        | Inst::FloatBinOp { dst, .. } | Inst::FloatUnOp { dst, .. } | Inst::LoadElem { dst, .. }
        | Inst::IntCast { dst, .. } | Inst::Float32BinOp { dst, .. } | Inst::FloatCast { dst, .. }
        | Inst::Spawn { dst, .. } | Inst::LoadFuncAddr { dst, .. } | Inst::TrampAddr { dst } => mv(dst),
        Inst::StackAddr { dst, byte_offset } => { mv(dst); *byte_offset += soff; }
        Inst::Call { dst, .. } | Inst::CallIndirect { dst, .. } | Inst::SimdOp { dst, .. } => if let Some(d) = dst { mv(d); },
        Inst::RtCall { ret_slots: 1, dst: Some(d), .. } => mv(d),
        Inst::Label(l) | Inst::Jump(l) => ml(l),
        Inst::Branch { then_lbl, else_lbl, .. } => { ml(then_lbl); ml(else_lbl); }
        _ => {}
    }
}

fn inline_site(
    caller: &mut IrFunc, callee: &IrFunc, dst: Option<VReg>, args: &[VReg], out: &mut Vec<Inst>,
) {
    let voff = caller.vreg_count;
    let loff = caller.label_count;
    let soff = (caller.local_stack_bytes + 7) & !7;
    let done_lbl = LabelId(loff + callee.label_count);
    caller.vreg_count += callee.vreg_count.max(callee.param_count);
    caller.label_count += callee.label_count + 1;
    caller.local_stack_bytes = soff + ((callee.local_stack_bytes + 7) & !7);
    for (i, &arg) in args.iter().enumerate() {
        out.push(Inst::Mov { dst: VReg(voff + i as u32), src: arg });
    }
    for inst in &callee.insts {
        let mut cloned = inst.clone();
        remap_inst(&mut cloned, voff, loff, soff);
        if let Inst::Ret { val } = cloned {
            if let (Some(d), Some(rv)) = (dst, val) { out.push(Inst::Mov { dst: d, src: rv }); }
            out.push(Inst::Jump(done_lbl));
        } else {
            out.push(cloned);
        }
    }
    out.push(Inst::Label(done_lbl));
    let _ = inst_def;
}

fn clone_func(f: &IrFunc) -> IrFunc {
    IrFunc {
        id: f.id, name: f.name.clone(), is_main: f.is_main, param_count: f.param_count,
        param_kinds: f.param_kinds.clone(), vreg_count: f.vreg_count, label_count: f.label_count,
        local_stack_bytes: f.local_stack_bytes, src_file: f.src_file.clone(), src_line: f.src_line,
        insts: f.insts.clone(),
    }
}

fn first_eligible_call(caller: &IrFunc, snapshot: &[Option<IrFunc>], spawns: &FastSet<FuncId>) -> Option<usize> {
    caller.insts.iter().position(|inst| {
        if let Inst::Call { func, args, .. } = inst {
            if let Some(Some(callee)) = snapshot.get(func.0 as usize) {
                return callee_eligible(caller, callee, args.len(), spawns);
            }
        }
        false
    })
}

pub fn inline_small_calls(ir: &mut IrModule) {
    let (spawns, called) = collect_spawn_and_call_targets(ir);
    if called.is_empty() { return; }
    let mut any_snap = false;
    let snapshot: Vec<Option<IrFunc>> = ir.funcs.iter().map(|f| {
        if !f.insts.is_empty() && f.insts.len() <= 28 && !f.is_main
            && !spawns.contains(&f.id) && called.contains(&f.id)
        {
            any_snap = true;
            Some(clone_func(f))
        } else { None }
    }).collect();
    if !any_snap { return; }
    for caller in &mut ir.funcs {
        if caller.insts.len() > 2048 { continue; }
        let Some(first_pos) = first_eligible_call(caller, &snapshot, &spawns) else { continue; };
        let mut added = 0usize;
        let mut out = Vec::with_capacity(caller.insts.len());
        let mut orig = std::mem::take(&mut caller.insts).into_iter();
        out.extend(orig.by_ref().take(first_pos));
        for inst in orig {
            if let Inst::Call { dst, func, args } = &inst {
                if let Some(Some(callee)) = snapshot.get(func.0 as usize) {
                    if added < 256 && callee_eligible(caller, callee, args.len(), &spawns) {
                        inline_site(caller, callee, *dst, args, &mut out);
                        added += callee.insts.len();
                        continue;
                    }
                }
            }
            out.push(inst);
        }
        caller.insts = out;
    }
}
