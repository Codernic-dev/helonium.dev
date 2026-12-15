// SPDX-License-Identifier: Apache-2.0

use std::collections::HashMap;

use super::cfg::{mutates_memory, push_uses};
use crate::ir::{FuncId, Inst, IrBinOp, IrFunc, VReg};

fn orig_mask(origin: &HashMap<VReg, u64>, v: VReg) -> u64 {
    origin.get(&v).copied().unwrap_or(0)
}

fn compute_param_origins(func: &IrFunc, n_params: usize) -> HashMap<VReg, u64> {
    let mut origin: HashMap<VReg, u64> = (0..n_params).map(|i| (VReg(i as u32), 1u64 << i)).collect();
    loop {
        let mut changed = false;
        for inst in &func.insts {
            let (dst, mask) = match *inst {
                Inst::Mov { dst, src } => (dst, orig_mask(&origin, src)),
                Inst::BinOp { op: IrBinOp::Add | IrBinOp::Sub, dst, lhs, rhs } => {
                    (dst, orig_mask(&origin, lhs) | orig_mask(&origin, rhs))
                }
                _ => continue,
            };
            if mask != 0 {
                let entry = origin.entry(dst).or_insert(0);
                if (*entry & mask) != mask { *entry |= mask; changed = true; }
            }
        }
        if !changed { break; }
    }
    origin
}

pub(super) fn scan_param_uses(func: &IrFunc) -> (u64, u64, Vec<(FuncId, usize, u64)>) {
    let n_params = (func.param_count as usize).min(64);
    if n_params == 0 { return (0, 0, Vec::new()); }
    let origin = compute_param_origins(func, n_params);
    let all_mask = if n_params == 64 { u64::MAX } else { (1u64 << n_params) - 1 };
    let (mut local_nocap, mut local_ro) = (all_mask, all_mask);
    let (mut param_calls, mut uses) = (Vec::new(), Vec::new());
    for inst in &func.insts {
        match *inst {
            Inst::Store64 { src, addr, .. } => {
                local_nocap &= !orig_mask(&origin, src);
                local_ro &= !orig_mask(&origin, addr);
            }
            Inst::StoreElem { ptr, val, .. } => {
                local_nocap &= !orig_mask(&origin, val);
                local_ro &= !orig_mask(&origin, ptr);
            }
            Inst::Ret { val: Some(v) } => local_nocap &= !orig_mask(&origin, v),
            Inst::RetPair { v0, v1 } => {
                local_nocap &= !orig_mask(&origin, v0) & !orig_mask(&origin, v1);
            }
            Inst::SimdOp { ref args, .. } if mutates_memory(inst) => {
                for &a in args { local_ro &= !orig_mask(&origin, a); }
            }
            Inst::CallIndirect { .. } | Inst::RtCall { .. } | Inst::Spawn { .. } => {
                uses.clear();
                push_uses(inst, &mut uses);
                for &u in &uses { local_nocap &= !orig_mask(&origin, u); }
            }
            Inst::Call { func: callee, ref args, .. } | Inst::CallPair { func: callee, ref args, .. } => {
                for (j, &arg) in args.iter().enumerate() {
                    let m = orig_mask(&origin, arg);
                    if m != 0 { param_calls.push((callee, j, m)); }
                }
            }
            _ => {}
        }
    }
    (local_nocap, local_ro & local_nocap, param_calls)
}
