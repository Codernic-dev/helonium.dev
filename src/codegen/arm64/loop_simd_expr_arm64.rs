// SPDX-License-Identifier: Apache-2.0

use std::collections::HashMap;

use super::encoding::{emit_mov_imm64, enc_add_imm12, enc_add_reg};
use super::inst_mem::{allocated_reg, emit_load_vreg, lookup_vloc};
use super::loop_simd_arm64::{enc_add_2d, enc_dup_2d, enc_eor_16b, enc_ins_d1};
use crate::ir::opt::regalloc::VLoc;
use crate::ir::{Inst, IrBinOp, ScalarKind, VReg};

#[derive(Copy, Clone)]
pub(super) enum ConstOrVReg {
    Const(i64),
    VReg(VReg),
}

#[derive(Copy, Clone)]
pub(super) enum SimdReduceKind {
    AddIv,
    AddExpr { op: IrBinOp, c: ConstOrVReg },
    AddArrI64 { ptr: VReg },
    XorArrI64 { ptr: VReg },
    AndArrI64 { ptr: VReg },
    OrArrI64 { ptr: VReg },
}

fn match_acc_binop(tail: &[Inst], val: VReg, iv: VReg, limit: VReg) -> Option<(VReg, IrBinOp)> {
    let Inst::BinOp { op, dst, lhs, rhs } = *tail.first()? else { return None; };
    if !matches!(op, IrBinOp::Add | IrBinOp::BitXor | IrBinOp::BitAnd | IrBinOp::BitOr) { return None; }
    let acc = match tail.len() {
        1 => dst,
        2 => match tail[1] { Inst::Mov { dst: md, src: ms } if ms == dst => md, _ => return None },
        _ => return None,
    };
    if acc == iv || acc == limit || acc == val { return None; }
    ((lhs == acc && rhs == val) || (rhs == acc && lhs == val)).then_some((acc, op))
}

pub(super) fn match_acc_add(tail: &[Inst], val: VReg, iv: VReg, limit: VReg) -> Option<VReg> {
    let (acc, op) = match_acc_binop(tail, val, iv, limit)?;
    (op == IrBinOp::Add).then_some(acc)
}

fn match_expr_reduce(
    body: &[Inst], iv: VReg, limit: VReg, consts: &HashMap<VReg, i64>,
) -> Option<(VReg, SimdReduceKind)> {
    let local_c = match body.first() {
        Some(&Inst::ConstInt { dst, val }) => Some((dst, val)),
        _ => None,
    };
    let rest = if local_c.is_some() { &body[1..] } else { body };
    let &Inst::BinOp { op, dst: tmp, lhs, rhs } = rest.first()? else { return None; };
    let (eff_op, c_vreg) = match op {
        IrBinOp::Add if lhs == iv && rhs == iv => (IrBinOp::Mul, None),
        IrBinOp::Add if lhs == iv && rhs != tmp => (IrBinOp::Add, Some(rhs)),
        IrBinOp::Add if rhs == iv && lhs != tmp => (IrBinOp::Add, Some(lhs)),
        IrBinOp::Sub if lhs == iv && rhs != iv && rhs != tmp => (IrBinOp::Sub, Some(rhs)),
        IrBinOp::Mul if lhs == iv && rhs != iv && rhs != tmp => (IrBinOp::Mul, Some(rhs)),
        IrBinOp::Mul if rhs == iv && lhs != iv && lhs != tmp => (IrBinOp::Mul, Some(lhs)),
        _ => return None,
    };
    let acc = match_acc_add(&rest[1..], tmp, iv, limit)?;
    let c = match c_vreg {
        None => ConstOrVReg::Const(2),
        Some(cv) if local_c.is_some_and(|(d, _)| d == cv) => ConstOrVReg::Const(local_c?.1),
        Some(cv) => match consts.get(&cv) {
            Some(&val) => ConstOrVReg::Const(val),
            None if local_c.is_none() && cv != acc => ConstOrVReg::VReg(cv),
            None => return None,
        },
    };
    Some((acc, SimdReduceKind::AddExpr { op: eff_op, c }))
}

pub(super) fn match_simd_reduce_arm64(
    body: &[Inst], iv: VReg, limit: VReg, consts: &HashMap<VReg, i64>,
) -> Option<(u32, u32, SimdReduceKind)> {
    let (acc, kind) = if let Some(acc) = match_acc_add(body, iv, iv, limit) {
        (acc, SimdReduceKind::AddIv)
    } else if let Some(&Inst::LoadElem { dst: elem, ptr, idx, kind: ScalarKind::I64 }) =
        body.first()
    {
        if idx != iv || ptr == iv || ptr == elem {
            return None;
        }
        let (acc, red_op) = match_acc_binop(&body[1..], elem, iv, limit)?;
        if acc == ptr {
            return None;
        }
        let k = match red_op {
            IrBinOp::BitXor => SimdReduceKind::XorArrI64 { ptr },
            IrBinOp::BitAnd => SimdReduceKind::AndArrI64 { ptr },
            IrBinOp::BitOr => SimdReduceKind::OrArrI64 { ptr },
            _ => SimdReduceKind::AddArrI64 { ptr },
        };
        (acc, k)
    } else {
        match_expr_reduce(body, iv, limit, consts)?
    };
    let iv_hw = allocated_reg(iv)?;
    let Some(VLoc::Reg(acc_hw)) = lookup_vloc(acc) else { return None; };
    if matches!(kind, SimdReduceKind::XorArrI64 { .. } | SimdReduceKind::AndArrI64 { .. } | SimdReduceKind::OrArrI64 { .. }) && (acc_hw == 9 || acc_hw == 10) {
        return None;
    }
    Some((iv_hw, acc_hw as u32, kind))
}

fn load_const_or_vreg_arm64(words: &mut Vec<u32>, vreg_base: u32, reg: u32, cv: ConstOrVReg) {
    match cv {
        ConstOrVReg::Const(val) => emit_mov_imm64(words, reg, val as u64),
        ConstOrVReg::VReg(v) => emit_load_vreg(words, vreg_base, reg, v),
    }
}

pub(super) fn emit_expr_preheader_arm64(
    words: &mut Vec<u32>, vreg_base: u32, iv_hw: u32, op: IrBinOp, c: ConstOrVReg,
) {
    for vd in 0..4u32 {
        words.push(enc_eor_16b(vd));
    }
    load_const_or_vreg_arm64(words, vreg_base, 10, c);
    match op {
        IrBinOp::Add => {
            words.push(enc_add_reg(9, iv_hw, 10));
            emit_mov_imm64(words, 10, 1);
        }
        IrBinOp::Sub => {
            words.push(0xcb0a_0009 | (iv_hw << 5));
            emit_mov_imm64(words, 10, 1);
        }
        IrBinOp::Mul => words.push(0x9b0a_7c09 | (iv_hw << 5)),
        _ => {}
    }
    words.push(enc_dup_2d(4, 9));
    words.push(enc_add_reg(9, 9, 10));
    words.push(enc_ins_d1(4, 9));
    words.push(enc_add_reg(10, 10, 10));
    words.push(enc_dup_2d(17, 10));
    for vd in 5..8u32 {
        words.push(enc_add_2d(vd, vd - 1, 17));
    }
    words.push(enc_add_reg(10, 10, 10));
    words.push(enc_add_reg(10, 10, 10));
    words.push(enc_dup_2d(16, 10));
}

pub(super) fn emit_arr_preheader_arm64(words: &mut Vec<u32>, vreg_base: u32, ptr: VReg, all_ones: bool) -> u32 {
    for vd in 0..4u32 {
        if all_ones { words.push(super::loop_simd_xor_arm64::enc_movi_2d_ones(vd)); }
        else { words.push(enc_eor_16b(vd)); }
    }
    if let Some(hw) = allocated_reg(ptr) {
        hw
    } else {
        emit_load_vreg(words, vreg_base, 15, ptr);
        15
    }
}

pub(super) fn emit_arr_loop_body_arm64(words: &mut Vec<u32>, iv_hw: u32, ptr_hw: u32, bit_op: Option<IrBinOp>) {
    words.push(0x8b00_0c00 | (iv_hw << 16) | (ptr_hw << 5) | 11);
    words.push(0xad40_1564);
    words.push(0xad41_1d66);
    for k in 0..4u32 {
        match bit_op {
            Some(op) => words.push(super::loop_simd_xor_arm64::enc_bit_16b(op, k, k, k + 4)),
            None => words.push(enc_add_2d(k, k, k + 4)),
        }
    }
    words.push(enc_add_imm12(iv_hw, iv_hw, 8));
}
