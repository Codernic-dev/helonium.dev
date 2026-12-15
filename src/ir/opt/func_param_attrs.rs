// SPDX-License-Identifier: Apache-2.0

use super::cfg::{mutates_memory, push_uses};
use crate::ir::{FuncId, Inst, IrBinOp, IrFunc, VReg};

#[inline]
fn orig_mask(origin: &[u64], v: VReg) -> u64 {
    origin.get(v.0 as usize).copied().unwrap_or(0)
}

fn compute_param_origins(func: &IrFunc, n_params: usize) -> Vec<u64> {
    let init_len = (func.vreg_count as usize).max(n_params).min(65536);
    let mut origin = vec![0u64; init_len];
    for (i, slot) in origin.iter_mut().take(n_params).enumerate() {
        *slot = 1u64 << i;
    }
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
                let di = dst.0 as usize;
                if di >= origin.len() { origin.resize(di + 1, 0); }
                if (origin[di] & mask) != mask { origin[di] |= mask; changed = true; }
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
