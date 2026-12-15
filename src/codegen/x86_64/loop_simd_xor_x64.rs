// SPDX-License-Identifier: Apache-2.0

use std::collections::HashMap;

use super::encoding::emit_jmp_placeholder;
use super::fast_emit::{emit_alu_reg_imm32, emit_alu_reg_reg, emit_mov_imm_x64, X64FnOpt};
use super::fn_prologue::FnCtxX64;
use super::loop_accum_x64::pick_bound_reg;
use super::loop_simd_expr_x64::ConstOrVReg;
use super::loop_simd_x64::{
    avx2_supported, emit_simd_merge, emit_simd_preheader, emit_vmovq_to_gpr, emit_vmovq_to_xmm,
    emit_vpaddq_ymm, emit_vpbroadcastq_ymm, emit_win64_restore_xmm, emit_win64_save_xmm,
};
use super::loop_unroll_x64::{
    emit_preheader_bound, emit_scalar_tail, emit_unroll_guard, EmitStateX64, UnrollCand,
};
use super::module::OsAbi;
use super::regalloc_x64::{emit_load_vreg_x64, lookup_vloc};
use crate::ir::opt::regalloc::VLoc;
use crate::ir::{Inst, IrBinOp, IrFunc, VReg};

fn match_acc_red(tail: &[Inst], val: VReg, iv: VReg, limit: VReg) -> Option<(VReg, IrBinOp)> {
    let Inst::BinOp { op, dst, lhs, rhs } = *tail.first()? else { return None; };
    if !matches!(op, IrBinOp::Add | IrBinOp::BitXor) {
        return None;
    }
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

fn match_xor_reduce_x64(
    body: &[Inst], iv: VReg, limit: VReg, consts: &HashMap<VReg, i64>,
) -> Option<(u8, u8, IrBinOp, ConstOrVReg)> {
    let local_c = match body.first() {
        Some(&Inst::ConstInt { dst, val }) => Some((dst, val)),
        _ => None,
    };
    let rest = if local_c.is_some() { &body[1..] } else { body };
    let &Inst::BinOp { op: IrBinOp::BitXor, dst: tmp, lhs, rhs } = rest.first()? else {
        return None;
    };
    let cv = if lhs == iv && rhs != iv && rhs != tmp {
        rhs
    } else if rhs == iv && lhs != iv && lhs != tmp {
        lhs
    } else {
        return None;
    };
    let (acc, red_op) = match_acc_red(&rest[1..], tmp, iv, limit)?;
    let c = if local_c.is_some_and(|(d, _)| d == cv) {
        ConstOrVReg::Const(local_c?.1)
    } else if let Some(&val) = consts.get(&cv) {
        ConstOrVReg::Const(val)
    } else if local_c.is_none() && cv != acc {
        ConstOrVReg::VReg(cv)
    } else {
        return None;
    };
    let (Some(VLoc::Reg(iv_hw)), Some(VLoc::Reg(acc_hw))) = (lookup_vloc(iv), lookup_vloc(acc))
    else {
        return None;
    };
    if acc_hw == 0 {
        return None;
    }
    Some((iv_hw, acc_hw, red_op, c))
}

pub(super) fn emit_vpxor_ymm(code: &mut Vec<u8>, dst: u8, s1: u8, s2: u8) {
    let b1 = (u8::from(dst < 8) << 7) | 0x40 | (u8::from(s2 < 8) << 5) | 0x01;
    let b2 = ((!s1 & 0x0f) << 3) | 0x05;
    let modrm = 0xc0 | ((dst & 7) << 3) | (s2 & 7);
    code.extend_from_slice(&[0xc4, b1, b2, 0xef, modrm]);
}

fn emit_xor_preheader_x64(code: &mut Vec<u8>, stack: u32, iv_hw: u8, c: ConstOrVReg) {
    emit_simd_preheader(code, iv_hw);
    match c {
        ConstOrVReg::Const(val) => emit_mov_imm_x64(code, 0, val),
        ConstOrVReg::VReg(v) => emit_load_vreg_x64(code, stack, 0, v),
    }
    emit_vmovq_to_xmm(code, 10, 0);
    emit_vpbroadcastq_ymm(code, 10, 10);
}

fn emit_xor_body_x64(code: &mut Vec<u8>, iv_hw: u8, red_op: IrBinOp) {
    for k in 0..4u8 {
        emit_vpxor_ymm(code, 11, k + 4, 10);
        if red_op == IrBinOp::Add {
            emit_vpaddq_ymm(code, k, k, 11);
        } else {
            emit_vpxor_ymm(code, k, k, 11);
        }
    }
    for k in 4..8u8 {
        emit_vpaddq_ymm(code, k, k, 8);
    }
    emit_alu_reg_imm32(code, 0, iv_hw, 16);
}

pub(super) fn emit_xor_merge_x64(code: &mut Vec<u8>, acc_hw: u8) {
    emit_vpxor_ymm(code, 0, 0, 1);
    emit_vpxor_ymm(code, 2, 2, 3);
    emit_vpxor_ymm(code, 0, 0, 2);
    code.extend_from_slice(&[0xc4, 0xe3, 0x7d, 0x39, 0xc1, 0x01]);
    code.extend_from_slice(&[0xc5, 0xf9, 0xef, 0xc1]);
    code.extend_from_slice(&[0xc5, 0xf9, 0x70, 0xc8, 0xee]);
    code.extend_from_slice(&[0xc5, 0xf9, 0xef, 0xc1]);
    emit_vmovq_to_gpr(code, 0, 0);
    emit_alu_reg_reg(code, 0x31, acc_hw, 0);
    code.extend_from_slice(&[0xc5, 0xf8, 0x77]);
}

pub(super) fn try_emit_simd_xor_x64(
    f: &IrFunc, cand: &UnrollCand, consts: &HashMap<VReg, i64>,
    st: &mut EmitStateX64<'_>, ctx: &FnCtxX64, opt: &X64FnOpt,
) -> Option<usize> {
    if !avx2_supported() {
        return None;
    }
    let body_slice = &f.insts[cand.body_start..cand.iv_step_start];
    let (iv_hw, acc_hw, red_op, c) =
        match_xor_reduce_x64(body_slice, cand.bounds.iv, cand.bounds.limit, consts)?;
    let win64 = ctx.abi == OsAbi::Windows;
    let bound_reg = pick_bound_reg(body_slice, None, win64);
    st.label_offsets[cand.hdr_lbl.0 as usize] = st.code.len();
    if win64 { emit_win64_save_xmm(st.code, 6); }
    emit_xor_preheader_x64(st.code, ctx.local_stack_bytes, iv_hw, c);
    let adj = if cand.body_lbl.is_some() { 15 } else { 16 };
    let pre_jo = bound_reg.and_then(|br| {
        emit_preheader_bound(st.code, ctx.local_stack_bytes, opt, &cand.bounds, br, adj)
    });
    let simd_hdr_off = st.code.len();
    let mut guard_disps =
        emit_unroll_guard(st.code, ctx.local_stack_bytes, opt, &cand.bounds, adj, bound_reg);
    if let Some(d) = pre_jo {
        guard_disps.push(d);
    }
    emit_xor_body_x64(st.code, iv_hw, red_op);
    let d_back = emit_jmp_placeholder(st.code);
    st.fixups.push(super::blob::Fixup::Rel32 { disp_pos: d_back, target_off: simd_hdr_off });
    let merge_off = st.code.len();
    for d in guard_disps {
        st.fixups.push(super::blob::Fixup::Rel32 { disp_pos: d, target_off: merge_off });
    }
    if red_op == IrBinOp::Add { emit_simd_merge(st.code, acc_hw); } else { emit_xor_merge_x64(st.code, acc_hw); }
    if win64 { emit_win64_restore_xmm(st.code, 6); }
    let scalar_off = st.code.len();
    emit_scalar_tail(f, cand, scalar_off, st, ctx, opt);
    Some(cand.end_idx)
}
