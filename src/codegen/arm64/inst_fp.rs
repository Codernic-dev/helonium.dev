// SPDX-License-Identifier: Apache-2.0

use super::encoding::enc_cset;
use super::inst_mem::{emit_load_vreg, emit_store_vreg};
use crate::ir::{Inst, IrFloatOp, IrFloatUnOp, VReg};

pub fn emit_float_binop(
    words: &mut Vec<u32>,
    vreg_base: u32,
    op: IrFloatOp,
    dst: VReg,
    lhs: VReg,
    rhs: VReg,
) {
    emit_load_vreg(words, vreg_base, 9, lhs);
    emit_load_vreg(words, vreg_base, 10, rhs);
    words.push(0x9e67_0120);
    words.push(0x9e67_0141);
    match op {
        IrFloatOp::Add => { words.push(0x1e61_2800); words.push(0x9e66_000b); }
        IrFloatOp::Sub => { words.push(0x1e61_3800); words.push(0x9e66_000b); }
        IrFloatOp::Mul => { words.push(0x1e61_0800); words.push(0x9e66_000b); }
        IrFloatOp::Div => { words.push(0x1e61_1800); words.push(0x9e66_000b); }
        IrFloatOp::Eq => { words.push(0x1e61_2000); words.push(enc_cset(11, 0x0)); }
        IrFloatOp::Ne => { words.push(0x1e61_2000); words.push(enc_cset(11, 0x1)); }
        IrFloatOp::Lt => { words.push(0x1e61_2000); words.push(enc_cset(11, 0x4)); }
        IrFloatOp::Le => { words.push(0x1e61_2000); words.push(enc_cset(11, 0x9)); }
        IrFloatOp::Gt => { words.push(0x1e61_2000); words.push(enc_cset(11, 0xc)); }
        IrFloatOp::Ge => { words.push(0x1e61_2000); words.push(enc_cset(11, 0xa)); }
    }
    emit_store_vreg(words, vreg_base, dst, 11);
}

pub fn emit_float_unop(
    words: &mut Vec<u32>,
    vreg_base: u32,
    op: IrFloatUnOp,
    dst: VReg,
    src: VReg,
) {
    emit_load_vreg(words, vreg_base, 9, src);
    match op {
        IrFloatUnOp::Neg => {
            words.push(0x9e67_0120); words.push(0x1e61_4000); words.push(0x9e66_000b);
        }
        IrFloatUnOp::Sqrt => {
            words.push(0x9e67_0120); words.push(0x1e61_c000); words.push(0x9e66_000b);
        }
        IrFloatUnOp::Abs => {
            words.push(0x9e67_0120); words.push(0x1e60_c000); words.push(0x9e66_000b);
        }
        IrFloatUnOp::IsNan => {
            words.push(0x9e67_0120); words.push(0x1e60_2000); words.push(enc_cset(11, 0x6));
        }
        IrFloatUnOp::IntToF64 => {
            words.push(0x9e62_0120); words.push(0x9e66_000b);
        }
        IrFloatUnOp::F64ToInt => {
            words.push(0x9e67_0120); words.push(0x9e78_000b);
        }
    }
    emit_store_vreg(words, vreg_base, dst, 11);
}

pub fn compile_fp_inst(inst: &Inst, words: &mut Vec<u32>, vreg_base: u32) -> bool {
    match inst {
        Inst::FloatBinOp { op, dst, lhs, rhs } => {
            emit_float_binop(words, vreg_base, *op, *dst, *lhs, *rhs);
            true
        }
        Inst::FloatUnOp { op, dst, src } => {
            emit_float_unop(words, vreg_base, *op, *dst, *src);
            true
        }
        _ => false,
    }
}
