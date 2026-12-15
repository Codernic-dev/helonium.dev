// SPDX-License-Identifier: Apache-2.0

use super::cfg::{rewrite_def, rewrite_uses};
use super::fast_hash::{FastMap, FastSet};
use super::func_attrs::{FuncSummaries, FuncSummary};
use super::sret_analyze::{
    analyze_callee, collect_addr_taken, collect_caller_plans, CalleeSretInfo, CallerPlan,
};
use super::stack_alias::{build_stack_alias_info_with, count_global_defs, eff_offset, stack_root};
use crate::ir::{FuncId, Inst, IrFunc, IrModule, VReg};
use std::collections::HashMap;

fn is_written_in_entry(insts: &[Inst], target_eff: u32, sret_regs: &FastMap<VReg, i64>) -> bool {
    for inst in insts {
        match *inst {
            Inst::Label(_) | Inst::Jump(_) | Inst::Branch { .. } | Inst::Ret { .. } | Inst::Exit { .. } => {
                return false;
            }
            Inst::Store64 { addr, offset, .. } => {
                if let Some(&base) = sret_regs.get(&addr) {
                    if base + offset as i64 == target_eff as i64 { return true; }
                }
            }
            _ => {}
        }
    }
    false
}

fn shift_vregs_drop_param0(f: &mut IrFunc) {
    let shift = |v: VReg| if v.0 >= 1 { VReg(v.0 - 1) } else { v };
    for inst in &mut f.insts {
        rewrite_uses(inst, shift);
        if !matches!(inst, Inst::RtCall { ret_slots, .. } if *ret_slots != 1) {
            rewrite_def(inst, shift);
        }
        if let Inst::SimdOp { dst: Some(d), .. } = inst { *d = shift(*d); }
    }
    f.param_count -= 1;
    if f.param_kinds.len() > f.param_count as usize { f.param_kinds.remove(0); }
    f.vreg_count = f.vreg_count.saturating_sub(1);
}

fn sorted_live_offs(live_offs: &FastSet<u32>) -> Vec<u32> {
    let mut v: Vec<u32> = live_offs.iter().copied().collect();
    v.sort_unstable();
    v
}

fn promote_callee_to_regs(f: &mut IrFunc, info: &CalleeSretInfo, offs: &[u32]) {
    let hybrid = offs.len() >= 3;
    let (reg_offs, sret_offs) = if hybrid { (&offs[..2], &offs[2..]) } else { (offs, &[][..]) };
    let rvs: Vec<VReg> = reg_offs.iter().map(|_| {
        let r = VReg(f.vreg_count);
        f.vreg_count += 1;
        r
    }).collect();
    let mut out = Vec::with_capacity(f.insts.len() + reg_offs.len());
    for (&off, &rv) in reg_offs.iter().zip(&rvs) {
        if !is_written_in_entry(&f.insts, off, &info.sret_regs) {
            out.push(Inst::ConstInt { dst: rv, val: 0 });
        }
    }
    for inst in &f.insts {
        match *inst {
            Inst::Store64 { src, addr, offset } if info.sret_regs.contains_key(&addr) => {
                let eff = info.sret_regs[&addr] + offset as i64;
                if let Some(pos) = reg_offs.iter().position(|&o| eff == o as i64) {
                    out.push(Inst::Mov { dst: rvs[pos], src });
                } else if sret_offs.iter().any(|&o| eff == o as i64) {
                    out.push(inst.clone());
                }
            }
            Inst::Mov { dst, .. } | Inst::BinOp { dst, .. }
                if !hybrid && info.sret_regs.contains_key(&dst) => {}
            Inst::Ret { val: None } => match rvs.as_slice() {
                [v0, v1] => out.push(Inst::RetPair { v0: *v0, v1: *v1 }),
                [v0] => out.push(Inst::Ret { val: Some(*v0) }),
                _ => out.push(Inst::Ret { val: None }),
            },
            _ => out.push(inst.clone()),
        }
    }
    f.insts = out;
    if !hybrid { shift_vregs_drop_param0(f); }
}

fn rewrite_const_loads(
    ir: &mut IrModule, plans: &FastMap<FuncId, CallerPlan>, cands: &FastMap<FuncId, CalleeSretInfo>,
) {
    if plans.values().all(|p| p.const_offs.is_empty()) { return; }
    let mut sum: FuncSummaries = HashMap::new();
    for &fid in cands.keys() {
        sum.insert(fid, FuncSummary { nocapture_args: 1, ..FuncSummary::unknown() });
    }
    for caller in &mut ir.funcs {
        if !caller.insts.iter().any(|i| matches!(
            i, Inst::Call { dst: None, func, .. } if plans.get(func).is_some_and(|p| !p.const_offs.is_empty())
        )) {
            continue;
        }
        let defs = count_global_defs(&caller.insts);
        let alias = build_stack_alias_info_with(&caller.insts, &defs, &sum);
        let mut root_map: FastMap<u32, (u32, FuncId)> = FastMap::default();
        for inst in &caller.insts {
            if let Inst::Call { dst: None, func, args } = inst {
                if plans.get(func).is_some_and(|p| !p.const_offs.is_empty()) {
                    if let Some(&(r, b)) = args.first().and_then(|a| alias.stack_regs.get(a)) {
                        root_map.insert(r, (b, *func));
                    }
                }
            }
        }
        if root_map.is_empty() { continue; }
        for inst in &mut caller.insts {
            if let Inst::Load64 { dst, addr, offset } = *inst {
                let Some(root) = stack_root(addr, &alias) else { continue; };
                let Some(&(base_off, fid)) = root_map.get(&root) else { continue; };
                let Some(&(_, cur)) = alias.stack_regs.get(&addr) else { continue; };
                let Some(eff) = eff_offset(cur, offset) else { continue; };
                let rel = eff as i64 - base_off as i64;
                if rel >= 0 {
                    if let Some(&k) = plans[&fid].const_offs.get(&(rel as u32)) {
                        *inst = Inst::ConstInt { dst, val: k };
                    }
                }
            }
        }
    }
}

fn rewrite_caller_sites(caller: &mut IrFunc, plans: &FastMap<FuncId, CallerPlan>) {
    let has_promoted = caller.insts.iter().any(|i| {
        matches!(i, Inst::Call { dst: None, func, .. } if plans.contains_key(func))
    });
    if !has_promoted { return; }
    let mut out = Vec::with_capacity(caller.insts.len());
    let orig = std::mem::take(&mut caller.insts);
    for inst in orig {
        if let Inst::Call { dst: None, func, mut args } = inst {
            if let Some(plan) = plans.get(&func) {
                let offs = sorted_live_offs(&plan.live_offs);
                let sret_arg = if offs.len() >= 3 { args[0] } else { args.remove(0) };
                match offs.as_slice() {
                    [off0, off1, ..] => {
                        let (t0, t1) = (VReg(caller.vreg_count), VReg(caller.vreg_count + 1));
                        caller.vreg_count += 2;
                        out.push(Inst::CallPair { dst0: t0, dst1: t1, func, args });
                        out.push(Inst::Store64 { src: t0, addr: sret_arg, offset: *off0 as i32 });
                        out.push(Inst::Store64 { src: t1, addr: sret_arg, offset: *off1 as i32 });
                    }
                    [off0] => {
                        let tmp = VReg(caller.vreg_count);
                        caller.vreg_count += 1;
                        out.push(Inst::Call { dst: Some(tmp), func, args });
                        out.push(Inst::Store64 { src: tmp, addr: sret_arg, offset: *off0 as i32 });
                    }
                    [] => out.push(Inst::Call { dst: None, func, args }),
                }
                continue;
            }
            out.push(Inst::Call { dst: None, func, args });
        } else {
            out.push(inst);
        }
    }
    caller.insts = out;
}

pub fn run_sret_sroa(ir: &mut IrModule) {
    let any_cand = ir.funcs.iter().any(|f| {
        !f.is_main && f.param_count > 0 && f.insts.iter().any(|i| matches!(i, Inst::Store64 { .. }))
    });
    if !any_cand { return; }
    let addr_taken = collect_addr_taken(ir);
    let cands: FastMap<FuncId, CalleeSretInfo> = ir.funcs.iter()
        .filter_map(|f| analyze_callee(f, &addr_taken).map(|info| (f.id, info)))
        .collect();
    if cands.is_empty() { return; }
    let mut plans = collect_caller_plans(ir, &cands);
    if plans.is_empty() { return; }
    for plan in plans.values_mut() {
        plan.live_offs.retain(|o| !plan.const_offs.contains_key(o));
    }
    rewrite_const_loads(ir, &plans, &cands);
    for f in &mut ir.funcs {
        let Some(plan) = plans.get(&f.id) else { continue; };
        let Some(info) = cands.get(&f.id) else { continue; };
        let offs = sorted_live_offs(&plan.live_offs);
        promote_callee_to_regs(f, info, &offs);
    }
    for caller in &mut ir.funcs {
        rewrite_caller_sites(caller, &plans);
    }
}
