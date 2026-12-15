// SPDX-License-Identifier: Apache-2.0

use super::cfg::inst_def;
use super::fast_hash::FastMap;
use crate::ir::{Inst, IrBinOp, IrFunc, VReg};

fn global_def_counts(func: &IrFunc) -> FastMap<VReg, usize> {
    let mut counts = FastMap::default();
    for ins in &func.insts {
        if let Some(d) = inst_def(ins) {
            *counts.entry(d).or_insert(0) += 1;
        }
    }
    counts
}

fn peephole_identities(func: &mut IrFunc) {
    if !func.insts.iter().any(|i| matches!(i, Inst::ConstInt { val: 0 | 1, .. })) { return; }
    let defs = global_def_counts(func);
    let mut consts: FastMap<VReg, i64> = FastMap::default();
    for inst in &func.insts {
        if let Inst::ConstInt { dst, val } = *inst {
            if defs.get(&dst).copied().unwrap_or(0) == 1 {
                consts.insert(dst, val);
            }
        }
    }
    for inst in &mut func.insts {
        if let Inst::BinOp { op, dst, lhs, rhs } = *inst {
            let rv = consts.get(&rhs).copied();
            let lv = consts.get(&lhs).copied();
            if matches!(op, IrBinOp::Add | IrBinOp::Sub) && rv == Some(0) {
                *inst = Inst::Mov { dst, src: lhs };
            } else if op == IrBinOp::Add && lv == Some(0) {
                *inst = Inst::Mov { dst, src: rhs };
            } else if op == IrBinOp::Mul && rv == Some(1) {
                *inst = Inst::Mov { dst, src: lhs };
            } else if op == IrBinOp::Mul && lv == Some(1) {
                *inst = Inst::Mov { dst, src: rhs };
            } else if op == IrBinOp::Mul && (rv == Some(0) || lv == Some(0)) {
                *inst = Inst::ConstInt { dst, val: 0 };
            }
        }
    }
}

pub fn run_unroll_and_peephole(func: &mut IrFunc) {
    peephole_identities(func);
    func.insts.retain(|ins| !matches!(ins, Inst::Mov { dst, src } if dst == src));
}
