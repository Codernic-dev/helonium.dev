// SPDX-License-Identifier: Apache-2.0

use super::cfg::inst_def;
use super::fast_hash::FastMap;
use crate::ir::{Inst, IrBinOp, IrFunc, VReg};

pub fn run_devirt(func: &mut IrFunc) {
    if !func.insts.iter().any(|i| matches!(i, Inst::Branch { .. })) { return; }
    let mut consts: FastMap<VReg, i64> = FastMap::default();
    let mut slot_tag: FastMap<(VReg, i32), i64> = FastMap::default();
    for inst in &mut func.insts {
        match *inst {
            Inst::ConstInt { dst, val } => { consts.insert(dst, val); }
            Inst::Mov { dst, src } => {
                if let Some(&v) = consts.get(&src) { consts.insert(dst, v); }
                else { consts.remove(&dst); }
            }
            Inst::Store64 { src, addr, offset: 8 } => {
                if let Some(&v) = consts.get(&src) { slot_tag.insert((addr, 8), v); }
                else { slot_tag.remove(&(addr, 8)); }
            }
            Inst::Load64 { dst, addr, offset: 8 } => {
                if let Some(&v) = slot_tag.get(&(addr, 8)) { consts.insert(dst, v); }
                else { consts.remove(&dst); }
            }
            Inst::BinOp { op: IrBinOp::Eq, dst, lhs, rhs } => {
                if let (Some(&a), Some(&b)) = (consts.get(&lhs), consts.get(&rhs)) {
                    consts.insert(dst, i64::from(a == b));
                } else {
                    consts.remove(&dst);
                }
            }
            Inst::Branch { cond, then_lbl, else_lbl } => {
                if let Some(&c) = consts.get(&cond) {
                    *inst = Inst::Jump(if c != 0 { then_lbl } else { else_lbl });
                }
            }
            Inst::Label(_) => { slot_tag.clear(); consts.clear(); }
            _ => { if let Some(d) = inst_def(inst) { consts.remove(&d); } }
        }
    }
}
