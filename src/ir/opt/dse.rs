// SPDX-License-Identifier: Apache-2.0

use super::cfg::{build_blocks, inst_defs, BasicBlock};
use super::fast_hash::FastMap;
use super::func_attrs::FuncSummaries;
use super::licm_mem::{build_func_mem_info_with, FuncMemInfo};
use super::stack_alias::{
    call_clobbers_addr, call_may_access_addr, canon_stack_addr, is_non_escaped_root, ptrs_may_alias,
    StackAliasInfo,
};
use crate::ir::{Inst, IrFunc, VReg};

fn is_non_escaped(v: VReg, mem: &FuncMemInfo) -> bool {
    is_non_escaped_root(v, &mem.alias).is_some()
}

fn may_alias(a1: VReg, o1: i32, a2: VReg, o2: i32, mem: &FuncMemInfo) -> bool {
    ptrs_may_alias(a1, o1 as i64, a2, o2 as i64, &mem.alias)
}

fn same_loc(a1: VReg, o1: i32, a2: VReg, o2: i32, mem: &FuncMemInfo) -> bool {
    if a1 == a2 && o1 == o2 { return true; }
    matches!(
        (canon_stack_addr(a1, o1 as i64, &mem.alias), canon_stack_addr(a2, o2 as i64, &mem.alias)),
        (Some(k1), Some(k2)) if k1 == k2
    )
}

fn is_opaque_mem_inst(inst: &Inst) -> bool {
    matches!(
        inst,
        Inst::Call { .. }
            | Inst::CallPair { .. }
            | Inst::CallIndirect { .. }
            | Inst::RtCall { .. }
            | Inst::Spawn { .. }
            | Inst::SimdOp { .. }
            | Inst::LoadElem { .. }
            | Inst::StoreElem { .. }
            | Inst::PrintInt { .. }
            | Inst::PrintBool { .. }
            | Inst::PrintStr { .. }
    )
}

fn dse_block_backward(
    insts: &[Inst], blk: &BasicBlock, mem: &FuncMemInfo, summaries: &FuncSummaries, dead: &mut [bool],
) {
    let mut overwritten: Vec<(VReg, i32)> = Vec::new();
    for i in (blk.start..blk.end).rev() {
        if dead[i] { continue; }
        match insts[i] {
            Inst::Store64 { addr, offset, .. } => {
                if overwritten.iter().any(|&(a, o)| same_loc(a, o, addr, offset, mem)) { dead[i] = true; }
                else { overwritten.push((addr, offset)); }
            }
            Inst::Load64 { dst, addr, offset } => {
                overwritten.retain(|&(sa, so)| sa != dst && !may_alias(sa, so, addr, offset, mem));
            }
            Inst::Ret { .. } | Inst::RetPair { .. } | Inst::Exit { .. } => overwritten.clear(),
            Inst::Call { func, ref args, dst } => {
                overwritten.retain(|&(sa, _)| {
                    Some(sa) != dst && !call_may_access_addr(func, args, sa, &mem.alias, summaries)
                });
            }
            Inst::CallPair { func, ref args, dst0, dst1 } => {
                overwritten.retain(|&(sa, _)| {
                    sa != dst0 && sa != dst1 && !call_may_access_addr(func, args, sa, &mem.alias, summaries)
                });
            }
            _ if is_opaque_mem_inst(&insts[i]) => {
                let ds = inst_defs(&insts[i]);
                overwritten.retain(|&(sa, _)| !ds.contains(&Some(sa)) && is_non_escaped(sa, mem));
            }
            _ => if !overwritten.is_empty() {
                for d in inst_defs(&insts[i]).into_iter().flatten() { overwritten.retain(|&(sa, _)| sa != d); }
            },
        }
    }
}

fn dse_block_forward(
    insts: &[Inst], blk: &BasicBlock, mem: &FuncMemInfo, summaries: &FuncSummaries, dead: &mut [bool],
) {
    let mut known: FastMap<(VReg, i32), VReg> = FastMap::default();
    for (i, inst) in insts.iter().enumerate().take(blk.end).skip(blk.start) {
        if dead[i] { continue; }
        match *inst {
            Inst::Store64 { src, addr, offset } => {
                if known.iter().any(|(&(ka, ko), &kv)| kv == src && same_loc(ka, ko, addr, offset, mem)) {
                    dead[i] = true;
                } else {
                    known.retain(|&(ka, ko), _| !may_alias(ka, ko, addr, offset, mem));
                    known.insert((addr, offset), src);
                }
            }
            Inst::Load64 { dst, addr, offset } => {
                known.retain(|&(ka, _), &mut v| ka != dst && v != dst);
                if dst != addr { known.insert((addr, offset), dst); }
            }
            Inst::Call { func, ref args, dst } => {
                known.retain(|&(ka, _), &mut v| {
                    Some(ka) != dst
                        && Some(v) != dst
                        && !call_clobbers_addr(func, args, ka, &mem.alias, summaries)
                });
            }
            Inst::CallPair { func, ref args, dst0, dst1 } => {
                known.retain(|&(ka, _), &mut v| {
                    ka != dst0 && ka != dst1 && v != dst0 && v != dst1
                        && !call_clobbers_addr(func, args, ka, &mem.alias, summaries)
                });
            }
            _ if is_opaque_mem_inst(inst) => {
                let ds = inst_defs(inst);
                known.retain(|&(ka, _), &mut v| !ds.contains(&Some(ka)) && !ds.contains(&Some(v)) && is_non_escaped(ka, mem));
            }
            _ => if !known.is_empty() {
                for d in inst_defs(inst).into_iter().flatten() { known.retain(|&(ka, _), &mut v| ka != d && v != d); }
            },
        }
    }
}

pub fn eliminate_dead_stores(func: &mut IrFunc) {
    eliminate_dead_stores_with(func, &FuncSummaries::default());
}

pub fn eliminate_dead_stores_with(func: &mut IrFunc, summaries: &FuncSummaries) {
    if !func.insts.iter().any(|i| matches!(i, Inst::Store64 { .. })) { return; }
    let mem = if func.insts.iter().any(|i| matches!(i, Inst::StackAddr { .. })) {
        let mut global_defs: FastMap<VReg, usize> = FastMap::default();
        for ins in &func.insts {
            for d in inst_defs(ins).into_iter().flatten() { *global_defs.entry(d).or_insert(0) += 1; }
        }
        build_func_mem_info_with(&func.insts, &global_defs, summaries)
    } else {
        FuncMemInfo { alias: StackAliasInfo::default() }
    };
    let blocks = build_blocks(&func.insts);
    let mut dead = vec![false; func.insts.len()];
    for blk in &blocks {
        dse_block_forward(&func.insts, blk, &mem, summaries, &mut dead);
        dse_block_backward(&func.insts, blk, &mem, summaries, &mut dead);
    }
    if blocks.len() > 1 {
        super::dse_cfg::dse_cfg_backward(&func.insts, &blocks, &mem, summaries, &mut dead);
    }
    if dead.iter().any(|&d| d) {
        let mut idx = 0usize;
        func.insts.retain(|_| {
            let keep = !dead[idx];
            idx += 1;
            keep
        });
    }
}
