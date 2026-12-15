// SPDX-License-Identifier: Apache-2.0

use std::collections::HashMap;

use super::fast_emit::{emit_alu_reg_imm32, emit_alu_reg_reg, emit_mov_imm_x64};
use super::loop_simd_x64::{
    emit_vmovq_to_xmm, emit_vpaddq_ymm, emit_vpbroadcastq_ymm, emit_vpxor_ymm_zero,
};
use super::regalloc_x64::{emit_load_vreg_x64, emit_mov_gpr, lookup_vloc};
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
        2 => match tail[1] {
            Inst::Mov { dst: md, src: ms } if ms == dst => md,
            _ => return None,
        },
        _ => return None,
    };
    if acc == iv || acc == limit || acc == val {
        return None;
    }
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

pub(super) fn match_simd_reduce_x64(
    body: &[Inst], iv: VReg, limit: VReg, consts: &HashMap<VReg, i64>,
) -> Option<(u8, u8, SimdReduceKind)> {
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
    let (Some(VLoc::Reg(iv_hw)), Some(VLoc::Reg(acc_hw))) = (lookup_vloc(iv), lookup_vloc(acc))
    else {
        return None;
    };
    if matches!(kind, SimdReduceKind::XorArrI64 { .. } | SimdReduceKind::AndArrI64 { .. } | SimdReduceKind::OrArrI64 { .. }) && acc_hw == 0 {
        return None;
    }
    Some((iv_hw, acc_hw, kind))
}

fn load_const_or_vreg_x64(code: &mut Vec<u8>, stack: u32, gpr: u8, cv: ConstOrVReg) {
    match cv {
        ConstOrVReg::Const(val) => emit_mov_imm_x64(code, gpr, val),
        ConstOrVReg::VReg(v) => emit_load_vreg_x64(code, stack, gpr, v),
    }
}

pub(super) fn emit_expr_preheader_x64(
    code: &mut Vec<u8>, stack: u32, iv_hw: u8, op: IrBinOp, c: ConstOrVReg,
) {
    for d in 0..4u8 {
        emit_vpxor_ymm_zero(code, d);
    }
    emit_mov_gpr(code, 0, iv_hw);
    load_const_or_vreg_x64(code, stack, 1, c);
    match op {
        IrBinOp::Add => {
            emit_alu_reg_reg(code, 0x01, 0, 1);
            emit_mov_imm_x64(code, 1, 1);
        }
        IrBinOp::Sub => {
            emit_alu_reg_reg(code, 0x29, 0, 1);
            emit_mov_imm_x64(code, 1, 1);
        }
        IrBinOp::Mul => code.extend_from_slice(&[0x48, 0x0f, 0xaf, 0xc1]),
        _ => {}
    }
    code.extend_from_slice(&[0x48, 0x83, 0xec, 0x20, 0x48, 0x89, 0x04, 0x24]);
    for disp in [8u8, 16, 24] {
        emit_alu_reg_reg(code, 0x01, 0, 1);
        code.extend_from_slice(&[0x48, 0x89, 0x44, 0x24, disp]);
    }
    code.extend_from_slice(&[0xc5, 0xfe, 0x6f, 0x24, 0x24, 0x48, 0x83, 0xc4, 0x20]);
    code.extend_from_slice(&[0x48, 0xc1, 0xe1, 0x02]);
    emit_vmovq_to_xmm(code, 9, 1);
    emit_vpbroadcastq_ymm(code, 9, 9);
    for k in 5..8u8 {
        emit_vpaddq_ymm(code, k, k - 1, 9);
    }
    code.extend_from_slice(&[0x48, 0xc1, 0xe1, 0x02]);
    emit_vmovq_to_xmm(code, 8, 1);
    emit_vpbroadcastq_ymm(code, 8, 8);
}

pub(super) fn emit_arr_preheader_x64(code: &mut Vec<u8>, stack: u32, ptr: VReg, all_ones: bool) -> u8 {
    for d in 0..4u8 {
        if all_ones { super::loop_simd_xor_x64::emit_vpcmpeqd_ymm_ones(code, d); }
        else { emit_vpxor_ymm_zero(code, d); }
    }
    match lookup_vloc(ptr) {
        Some(VLoc::Reg(hw)) if (hw & 7) != 5 => hw,
        _ => {
            emit_load_vreg_x64(code, stack, 2, ptr);
            2
        }
    }
}

pub(super) fn emit_vmovdqu_sib(code: &mut Vec<u8>, dst_ymm: u8, base: u8, iv_hw: u8, disp: u8) {
    let b1 = 0x80 | (u8::from(iv_hw < 8) << 6) | (u8::from(base < 8) << 5) | 0x01;
    let need_disp = disp != 0 || (base & 7) == 5;
    let mod_bits = if need_disp { 0x40 } else { 0x00 };
    let modrm = mod_bits | ((dst_ymm & 7) << 3) | 0x04;
    let sib = 0xc0 | ((iv_hw & 7) << 3) | (base & 7);
    code.extend_from_slice(&[0xc4, b1, 0x7e, 0x6f, modrm, sib]);
    if need_disp {
        code.push(disp);
    }
}

pub(super) fn emit_arr_loop_body_x64(code: &mut Vec<u8>, iv_hw: u8, base: u8, bit_op: Option<IrBinOp>) {
    for k in 0..4u8 {
        emit_vmovdqu_sib(code, k + 4, base, iv_hw, k * 32);
    }
    for k in 0..4u8 {
        match bit_op {
            Some(op) => super::loop_simd_xor_x64::emit_vpbit_ymm(code, op, k, k, k + 4),
            None => emit_vpaddq_ymm(code, k, k, k + 4),
        }
    }
    emit_alu_reg_imm32(code, 0, iv_hw, 16);
}
