// SPDX-License-Identifier: Apache-2.0

use super::cfg::{build_blocks, inst_def, BasicBlock};
use super::licm_mem::{build_func_mem_info, FuncMemInfo};
use crate::ir::{Inst, IrFunc, VReg};
use std::collections::HashMap;

fn is_non_escaped(v: VReg, mem: &FuncMemInfo) -> bool {
    mem.stack_slots.get(&v).is_some_and(|off| !mem.escaped_slots.contains(off))
}

fn may_alias(a1: VReg, o1: i32, a2: VReg, o2: i32, mem: &FuncMemInfo) -> bool {
    if a1 == a2 { return (o1 - o2).abs() < 8; }
    match (mem.stack_slots.get(&a1), mem.stack_slots.get(&a2)) {
        (Some(&b1), Some(&b2)) if b1 == b2 => (o1 - o2).abs() < 8,
        (Some(_), Some(_)) => true,
        (Some(_), None) => !is_non_escaped(a1, mem),
        (None, Some(_)) => !is_non_escaped(a2, mem),
        (None, None) => true,
    }
}

fn dse_block_backward(insts: &[Inst], blk: &BasicBlock, mem: &FuncMemInfo, dead: &mut [bool]) {
    let mut overwritten: Vec<(VReg, i32)> = Vec::new();
    for i in (blk.start..blk.end).rev() {
        if dead[i] { continue; }
        match insts[i] {
            Inst::Store64 { addr, offset, .. } => {
                if overwritten.iter().any(|&(a, o)| a == addr && o == offset) {
                    dead[i] = true;
                } else {
                    overwritten.push((addr, offset));
                }
            }
            Inst::Load64 { dst, addr, offset } => {
                overwritten.retain(|&(sa, so)| sa != dst && !may_alias(sa, so, addr, offset, mem));
            }
            Inst::Ret { .. } | Inst::Exit { .. } => overwritten.clear(),
            Inst::Call { .. } | Inst::CallIndirect { .. } | Inst::RtCall { .. }
            | Inst::Spawn { .. } | Inst::SimdOp { .. } | Inst::LoadElem { .. }
            | Inst::StoreElem { .. } | Inst::PrintInt { .. }
            | Inst::PrintBool { .. } | Inst::PrintStr { .. } => {
                let d = inst_def(&insts[i]);
                overwritten.retain(|&(sa, _)| Some(sa) != d && is_non_escaped(sa, mem));
            }
            _ => {
                if let Some(d) = inst_def(&insts[i]) {
                    overwritten.retain(|&(sa, _)| sa != d);
                }
            }
        }
    }
}

fn dse_block_forward(insts: &[Inst], blk: &BasicBlock, mem: &FuncMemInfo, dead: &mut [bool]) {
    let mut known: HashMap<(VReg, i32), VReg> = HashMap::new();
    for (i, inst) in insts.iter().enumerate().take(blk.end).skip(blk.start) {
        if dead[i] { continue; }
        match *inst {
            Inst::Store64 { src, addr, offset } => {
                if known.get(&(addr, offset)) == Some(&src) {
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
            Inst::Call { .. } | Inst::CallIndirect { .. } | Inst::RtCall { .. }
            | Inst::Spawn { .. } | Inst::SimdOp { .. } | Inst::StoreElem { .. } => {
                let d = inst_def(inst);
                known.retain(|&(ka, _), &mut v| {
                    Some(ka) != d && Some(v) != d && is_non_escaped(ka, mem)
                });
            }
            _ => {
                if let Some(d) = inst_def(inst) {
                    known.retain(|&(ka, _), &mut v| ka != d && v != d);
                }
            }
        }
    }
}

pub fn eliminate_dead_stores(func: &mut IrFunc) {
    if func.insts.is_empty() { return; }
    let mut global_defs: HashMap<VReg, usize> = HashMap::new();
    for ins in &func.insts {
        if let Some(d) = inst_def(ins) { *global_defs.entry(d).or_insert(0) += 1; }
    }
    let mem = build_func_mem_info(&func.insts, &global_defs);
    let blocks = build_blocks(&func.insts);
    let mut dead = vec![false; func.insts.len()];
    for blk in &blocks {
        dse_block_forward(&func.insts, blk, &mem, &mut dead);
        dse_block_backward(&func.insts, blk, &mem, &mut dead);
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
