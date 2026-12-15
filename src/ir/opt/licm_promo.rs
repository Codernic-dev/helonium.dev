// SPDX-License-Identifier: Apache-2.0

use std::collections::{HashMap, HashSet};

use super::cfg::{inst_def, push_uses};
use super::func_attrs::FuncSummaries;
use super::licm::{find_inner_loops, preheader_insert_pos};
use super::licm_mem::{
    build_func_mem_info_with, elem_aliases_ptr, load64_aliases_store64, summarize_loop_mem,
    FuncMemInfo, LoopMemSummary,
};
use super::licm_sink::{apply_loop_exits, find_loop_exit_targets};
use super::stack_alias::{call_passes_stack_root, eff_offset, stack_root, StackAliasInfo};
use crate::ir::{Inst, IrBinOp, IrFunc, VReg};

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
enum PromoKey { Const(u32, u32), Dyn(u32, VReg, i32) }

impl PromoKey {
    fn root(self) -> u32 { match self { Self::Const(r, _) | Self::Dyn(r, _, _) => r } }
}

fn stack_canon(addr: VReg, offset: i32, alias: &StackAliasInfo) -> Option<(u32, u32)> {
    let &(root, cur) = alias.stack_regs.get(&addr)?;
    eff_offset(cur, offset).map(|eff| (root, eff))
}

fn promo_key(
    addr: VReg, offset: i32, loop_defs: &HashSet<VReg>, alias: &StackAliasInfo,
) -> Option<PromoKey> {
    if let Some((r, e)) = stack_canon(addr, offset, alias) {
        Some(PromoKey::Const(r, e))
    } else if !loop_defs.contains(&addr) {
        alias.dyn_stack_regs.get(&addr).map(|&r| PromoKey::Dyn(r, addr, offset))
    } else {
        None
    }
}

fn mem_op_conflicts(
    op_addr: VReg, op_off: i32, cand_addr: VReg, cand_off: i32,
    canon: PromoKey, mem: &FuncMemInfo,
) -> bool {
    let root = canon.root();
    let is_esc = mem.alias.escaped_bases.contains(&root);
    if let Some(r2) = stack_root(op_addr, &mem.alias) {
        if r2 != root { return is_esc && mem.alias.escaped_bases.contains(&r2); }
        if let (PromoKey::Const(_, e1), Some((_, e2))) = (canon, stack_canon(op_addr, op_off, &mem.alias)) {
            return (e1 as i64 - e2 as i64).abs() < 8;
        }
        if let PromoKey::Dyn(_, ca, co) = canon {
            if op_addr == ca { return (co as i64 - op_off as i64).abs() < 8; }
        }
        return true;
    }
    is_esc || load64_aliases_store64(cand_addr, cand_off, op_addr, op_off, mem)
}

fn has_unsafe_root_use(ins: &Inst, root: u32, alias: &StackAliasInfo, uses: &mut Vec<VReg>) -> bool {
    let is_root = |v: VReg| stack_root(v, alias) == Some(root);
    match *ins {
        Inst::StackAddr { .. } | Inst::Load64 { .. } | Inst::Store64 { .. } => false,
        Inst::Mov { dst, .. } | Inst::BinOp { op: IrBinOp::Add | IrBinOp::Sub, dst, .. }
            if is_root(dst) => false,
        _ => {
            uses.clear();
            push_uses(ins, uses);
            uses.iter().any(|&u| is_root(u))
        }
    }
}

fn calls_and_elems_safe(
    slice: &[Inst], root: u32, addr: VReg, mem: &FuncMemInfo, lmem: &LoopMemSummary,
) -> bool {
    let is_esc = mem.alias.escaped_bases.contains(&root);
    if is_esc {
        if lmem.has_opaque_call || lmem.has_mem_read_call
            || !lmem.mutating_calls.is_empty() || !lmem.reading_calls.is_empty()
            || !lmem.store_elems.is_empty()
            || slice.iter().any(|i| matches!(i, Inst::LoadElem { .. }))
        {
            return false;
        }
        let mut uses = Vec::new();
        return !slice.iter().any(|i| has_unsafe_root_use(i, root, &mem.alias, &mut uses));
    }
    !lmem.mutating_calls.iter().any(|(_, a)| call_passes_stack_root(a, root, &mem.alias))
        && !lmem.reading_calls.iter().any(|(_, a)| call_passes_stack_root(a, root, &mem.alias))
        && !lmem.store_elems.iter().any(|&(sp, _)| elem_aliases_ptr(sp, addr, mem))
        && !slice.iter().any(|i| matches!(i, Inst::LoadElem { ptr, .. } if elem_aliases_ptr(*ptr, addr, mem)))
}

fn is_promotable_acc(
    slice: &[Inst], canon: PromoKey, sample: (VReg, i32),
    loop_defs: &HashSet<VReg>, mem: &FuncMemInfo, lmem: &LoopMemSummary,
) -> bool {
    let root = canon.root();
    let (addr, offset) = sample;
    if !calls_and_elems_safe(slice, root, addr, mem, lmem) { return false; }
    for ins in slice {
        match *ins {
            Inst::Load64 { dst, addr: la, offset: lo } => {
                if promo_key(la, lo, loop_defs, &mem.alias) == Some(canon) {
                    if loop_defs.contains(&la) || dst == la || stack_root(dst, &mem.alias).is_some() { return false; }
                } else if mem_op_conflicts(la, lo, addr, offset, canon, mem) { return false; }
            }
            Inst::Store64 { src, addr: sa, offset: so } => {
                if promo_key(sa, so, loop_defs, &mem.alias) == Some(canon) {
                    if loop_defs.contains(&sa) || stack_root(src, &mem.alias).is_some() { return false; }
                } else if mem_op_conflicts(sa, so, addr, offset, canon, mem) { return false; }
            }
            _ => {}
        }
    }
    true
}

fn find_acc_candidate(
    slice: &[Inst], loop_defs: &HashSet<VReg>, mem: &FuncMemInfo, lmem: &LoopMemSummary,
) -> Option<(PromoKey, (VReg, i32))> {
    let mut stats: HashMap<PromoKey, (bool, bool, VReg, i32)> = HashMap::new();
    let mut order = Vec::new();
    for ins in slice {
        let (is_load, addr, offset) = match *ins {
            Inst::Load64 { addr, offset, .. } => (true, addr, offset),
            Inst::Store64 { addr, offset, .. } => (false, addr, offset),
            _ => continue,
        };
        if loop_defs.contains(&addr) { continue; }
        let Some(canon) = promo_key(addr, offset, loop_defs, &mem.alias) else { continue; };
        let entry = stats.entry(canon).or_insert_with(|| {
            order.push(canon);
            (false, false, addr, offset)
        });
        if is_load { entry.0 = true; } else { entry.1 = true; }
    }
    for canon in order {
        let (has_l, has_s, addr, off) = stats[&canon];
        if has_l && has_s && is_promotable_acc(slice, canon, (addr, off), loop_defs, mem, lmem) {
            return Some((canon, (addr, off)));
        }
    }
    None
}

fn try_promote_one_loop(
    func: &mut IrFunc, start: usize, end: usize, mem: &FuncMemInfo, summaries: &FuncSummaries,
) -> bool {
    let Some(insert_pos) = preheader_insert_pos(&func.insts, start, end) else { return false; };
    let Some(targets) = find_loop_exit_targets(&func.insts, start, end) else { return false; };
    let slice = &func.insts[start..=end];
    let loop_defs: HashSet<VReg> = slice.iter().filter_map(inst_def).collect();
    let lmem = summarize_loop_mem(slice, summaries);
    let Some((canon, (addr, offset))) = find_acc_candidate(slice, &loop_defs, mem, &lmem) else {
        return false;
    };
    let acc_reg = VReg(func.vreg_count);
    func.vreg_count += 1;
    let mut edits = HashMap::new();
    for (rel, ins) in slice.iter().enumerate() {
        match *ins {
            Inst::Load64 { dst, addr: la, offset: lo }
                if promo_key(la, lo, &loop_defs, &mem.alias) == Some(canon) =>
            { edits.insert(start + rel, Some(Inst::Mov { dst, src: acc_reg })); }
            Inst::Store64 { src, addr: sa, offset: so }
                if promo_key(sa, so, &loop_defs, &mem.alias) == Some(canon) =>
            { edits.insert(start + rel, Some(Inst::Mov { dst: acc_reg, src })); }
            _ => {}
        }
    }
    let pre = Inst::Load64 { dst: acc_reg, addr, offset };
    let exit_store = [Inst::Store64 { src: acc_reg, addr, offset }];
    apply_loop_exits(func, &targets, (start, end), &edits, (Some((insert_pos, pre)), &exit_store));
    true
}

pub(super) fn promote_loop_accumulators(func: &mut IrFunc, summaries: &FuncSummaries) {
    if !func.insts.iter().any(|i| matches!(i, Inst::StackAddr { .. })) { return; }
    let mut loops = find_inner_loops(&func.insts);
    if loops.is_empty() { return; }
    for ins in &func.insts {
        if let Inst::Label(l) = *ins { func.label_count = func.label_count.max(l.0 + 1); }
    }
    let mut global_defs: HashMap<VReg, usize> = HashMap::new();
    for ins in &func.insts {
        if let Some(d) = inst_def(ins) { *global_defs.entry(d).or_insert(0) += 1; }
    }
    let mem = build_func_mem_info_with(&func.insts, &global_defs, summaries);
    for pass in 0..16 {
        if pass > 0 { loops = find_inner_loops(&func.insts); }
        let mut promoted = false;
        for &(start, end) in &loops {
            if try_promote_one_loop(func, start, end, &mem, summaries) { promoted = true; break; }
        }
        if !promoted { break; }
    }
}
