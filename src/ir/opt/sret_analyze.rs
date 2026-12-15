// SPDX-License-Identifier: Apache-2.0

use super::cfg::{inst_def, push_uses};
use super::fast_hash::{FastMap, FastSet};
use super::func_attrs::{FuncSummaries, FuncSummary};
use super::stack_alias::{build_stack_alias_info_with, count_global_defs, eff_offset, stack_root, StackAliasInfo};
use crate::ir::{FuncId, Inst, IrBinOp, IrFunc, IrModule, VReg};

pub struct CalleeSretInfo {
    pub sret_regs: FastMap<VReg, i64>,
    pub const_fields: FastMap<u32, i64>,
}

pub struct CallerPlan {
    pub live_offs: FastSet<u32>,
    pub const_offs: FastMap<u32, i64>,
}

pub fn collect_addr_taken(ir: &IrModule) -> FastSet<FuncId> {
    let mut out = FastSet::default();
    for f in &ir.funcs {
        for inst in &f.insts {
            if let Inst::LoadFuncAddr { func, .. } | Inst::Spawn { func, .. } = *inst {
                out.insert(func);
            }
        }
    }
    out
}

fn step_sret_reg(
    inst: &Inst, defs: &[u32], consts: &FastMap<VReg, i64>, regs: &mut FastMap<VReg, i64>,
) -> bool {
    let Some(dst) = inst_def(inst) else { return false; };
    if defs.get(dst.0 as usize).copied().unwrap_or(0) != 1 || regs.contains_key(&dst) { return false; }
    let resolved = match *inst {
        Inst::Mov { src, .. } => regs.get(&src).copied(),
        Inst::BinOp { op: IrBinOp::Add, lhs, rhs, .. } => regs.get(&lhs)
            .and_then(|&b| consts.get(&rhs).map(|&k| b + k))
            .or_else(|| regs.get(&rhs).and_then(|&b| consts.get(&lhs).map(|&k| b + k))),
        Inst::BinOp { op: IrBinOp::Sub, lhs, rhs, .. } => {
            regs.get(&lhs).and_then(|&b| consts.get(&rhs).map(|&k| b.wrapping_sub(k)))
        }
        _ => None,
    };
    if let Some(off) = resolved { regs.insert(dst, off); return true; }
    false
}

fn build_sret_regs(insts: &[Inst], defs: &[u32]) -> Option<(FastMap<VReg, i64>, FastMap<VReg, i64>)> {
    if defs.first().copied().unwrap_or(0) != 0 { return None; }
    let mut consts = FastMap::default();
    for inst in insts {
        if let Inst::ConstInt { dst, val } = *inst {
            if defs.get(dst.0 as usize).copied().unwrap_or(0) == 1 { consts.insert(dst, val); }
        }
    }
    let mut regs = FastMap::default();
    regs.insert(VReg(0), 0i64);
    while insts.iter().fold(false, |c, i| c | step_sret_reg(i, defs, &consts, &mut regs)) {}
    Some((regs, consts))
}

fn scan_callee_sret(insts: &[Inst], sret_regs: &FastMap<VReg, i64>) -> Option<Vec<(usize, u32, VReg)>> {
    let (mut stores, mut uses) = (Vec::new(), Vec::new());
    for (idx, inst) in insts.iter().enumerate() {
        match *inst {
            Inst::Ret { val: Some(_) } => return None,
            Inst::Ret { val: None } => {}
            Inst::Store64 { src, addr, offset } => {
                if sret_regs.contains_key(&src) { return None; }
                if let Some(&base) = sret_regs.get(&addr) {
                    let eff = base + offset as i64;
                    if eff < 0 || eff % 8 != 0 || eff > u32::MAX as i64 { return None; }
                    stores.push((idx, eff as u32, src));
                }
            }
            Inst::Load64 { addr, .. } if sret_regs.contains_key(&addr) => return None,
            Inst::Mov { dst, .. } | Inst::BinOp { dst, .. } if sret_regs.contains_key(&dst) => {}
            _ => {
                uses.clear();
                push_uses(inst, &mut uses);
                if uses.iter().any(|u| sret_regs.contains_key(u)) { return None; }
            }
        }
    }
    Some(stores)
}

fn find_const_fields(
    insts: &[Inst], stores: &[(usize, u32, VReg)], consts: &FastMap<VReg, i64>,
) -> FastMap<u32, i64> {
    let entry_end = insts.iter().position(|i| {
        matches!(i, Inst::Label(_) | Inst::Jump(_) | Inst::Branch { .. } | Inst::Ret { .. } | Inst::Exit { .. })
    }).unwrap_or(insts.len());
    let mut by_off: FastMap<u32, Option<i64>> = FastMap::default();
    let mut entry_written = FastSet::default();
    for &(idx, eff, src) in stores {
        if idx < entry_end { entry_written.insert(eff); }
        let val = consts.get(&src).copied();
        by_off.entry(eff)
            .and_modify(|cur| { if *cur != val { *cur = None; } })
            .or_insert(val);
    }
    by_off.into_iter()
        .filter_map(|(off, v)| v.filter(|_| entry_written.contains(&off)).map(|k| (off, k)))
        .collect()
}

pub fn analyze_callee(f: &IrFunc, addr_taken: &FastSet<FuncId>) -> Option<CalleeSretInfo> {
    if f.is_main || addr_taken.contains(&f.id) || f.param_count == 0
        || !f.insts.iter().any(|i| matches!(i, Inst::Store64 { .. }))
        || f.insts.iter().any(|i| matches!(i, Inst::Ret { val: Some(_) } | Inst::RetPair { .. }))
    {
        return None;
    }
    let defs = count_global_defs(&f.insts);
    let (sret_regs, consts) = build_sret_regs(&f.insts, &defs)?;
    let stores = scan_callee_sret(&f.insts, &sret_regs)?;
    if stores.is_empty() { return None; }
    let const_fields = find_const_fields(&f.insts, &stores, &consts);
    Some(CalleeSretInfo { sret_regs, const_fields })
}

fn check_root_uses(
    insts: &[Inst], root: u32, base_off: u32, fid: FuncId, alias: &StackAliasInfo,
) -> Option<(FastSet<u32>, bool)> {
    let (mut offs, mut has_store) = (FastSet::default(), false);
    for inst in insts {
        match *inst {
            Inst::Load64 { addr, offset, .. } if stack_root(addr, alias) == Some(root) => {
                let &(_, cur) = alias.stack_regs.get(&addr)?;
                let rel = eff_offset(cur, offset)? as i64 - base_off as i64;
                if rel < 0 || rel % 8 != 0 { return None; }
                offs.insert(rel as u32);
            }
            Inst::Store64 { addr, .. } if stack_root(addr, alias) == Some(root) => {
                has_store = true;
            }
            Inst::Call { dst: None, func, ref args } if func == fid => {
                let &(_, cur) = args.first().and_then(|a| alias.stack_regs.get(a))?;
                if cur != base_off || args[1..].iter().any(|&a| stack_root(a, alias) == Some(root)) {
                    return None;
                }
            }
            Inst::Call { ref args, .. } if args.iter().any(|&a| stack_root(a, alias) == Some(root)) => return None,
            _ => {}
        }
    }
    Some((offs, has_store))
}

pub fn collect_caller_plans(
    ir: &IrModule, cands: &FastMap<FuncId, CalleeSretInfo>,
) -> (FastMap<FuncId, CallerPlan>, FastMap<usize, StackAliasInfo>) {
    let mut sum: FuncSummaries = FastMap::default();
    for &fid in cands.keys() {
        sum.insert(fid, FuncSummary { nocapture_args: 1, ..FuncSummary::unknown() });
    }
    let mut plans: FastMap<FuncId, Option<CallerPlan>> = FastMap::default();
    let mut aliases: FastMap<usize, StackAliasInfo> = FastMap::default();
    for (ci, caller) in ir.funcs.iter().enumerate() {
        if !caller.insts.iter().any(|i| matches!(i, Inst::Call { dst: None, func, .. } if cands.contains_key(func))) {
            continue;
        }
        let defs = count_global_defs(&caller.insts);
        let alias = build_stack_alias_info_with(&caller.insts, &defs, &sum);
        for inst in &caller.insts {
            let Inst::Call { dst, func, args } = inst else { continue; };
            let Some(info) = cands.get(func) else { continue; };
            let ok = dst.is_none()
                && !args.is_empty()
                && alias.stack_regs.get(&args[0]).is_some_and(|&(r, b)| {
                    !alias.escaped_bases.contains(&r)
                        && !alias.dyn_stack_regs.values().any(|&dr| dr == r)
                        && check_root_uses(&caller.insts, r, b, *func, &alias).is_some_and(|(offs, has_st)| {
                            let entry = plans.entry(*func).or_insert_with(|| Some(CallerPlan {
                                live_offs: FastSet::default(),
                                const_offs: info.const_fields.clone(),
                            }));
                            if let Some(plan) = entry {
                                plan.live_offs.extend(offs);
                                if has_st { plan.const_offs.clear(); }
                            }
                            true
                        })
                });
            if !ok { plans.insert(*func, None); }
        }
        aliases.insert(ci, alias);
    }
    (plans.into_iter().filter_map(|(k, v)| v.map(|p| (k, p))).collect(), aliases)
}
