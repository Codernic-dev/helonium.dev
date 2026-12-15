// SPDX-License-Identifier: Apache-2.0

use super::encoding::emit_jmp_placeholder;
use super::fast_emit::{emit_alu_reg_imm32, X64FnOpt};
use super::fn_prologue::FnCtxX64;
use super::loop_accum_x64::pick_bound_reg;
use super::loop_simd_expr_x64::{emit_vmovdqu_sib, match_acc_add};
use super::loop_simd_x64::{
    avx2_supported, emit_simd_merge, emit_vpaddq_ymm, emit_vpxor_ymm_zero, emit_win64_restore_xmm,
    emit_win64_save_xmm, resolve_ptr_x64,
};
use super::loop_unroll_x64::{
    emit_preheader_bound, emit_scalar_tail, emit_unroll_guard, EmitStateX64, UnrollCand,
};
use super::module::OsAbi;
use super::regalloc_x64::lookup_vloc;
use crate::ir::opt::regalloc::VLoc;
use crate::ir::{Inst, IrBinOp, IrFunc, ScalarKind, VReg};

fn match_dot_i64(body: &[Inst], iv: VReg, limit: VReg) -> Option<(u8, u8, VReg, VReg)> {
    let Inst::LoadElem { dst: e1, ptr: p1, idx: i1, kind: ScalarKind::I64 } = *body.first()? else {
        return None;
    };
    let Inst::LoadElem { dst: e2, ptr: p2, idx: i2, kind: ScalarKind::I64 } = *body.get(1)? else {
        return None;
    };
    if i1 != iv || i2 != iv || p1 == iv || p1 == limit || p2 == iv || p2 == limit {
        return None;
    }
    if e1 == iv || e1 == limit || e1 == p1 || e1 == p2 || e2 == iv || e2 == limit || e2 == p1 || e2 == p2 || e2 == e1 {
        return None;
    }
    let &Inst::BinOp { op: IrBinOp::Mul, dst: prod, lhs, rhs } = body.get(2)? else {
        return None;
    };
    if !((lhs == e1 && rhs == e2) || (lhs == e2 && rhs == e1)) {
        return None;
    }
    let acc = match_acc_add(&body[3..], prod, iv, limit)?;
    if acc == p1 || acc == p2 {
        return None;
    }
    let (Some(VLoc::Reg(iv_hw)), Some(VLoc::Reg(acc_hw))) = (lookup_vloc(iv), lookup_vloc(acc))
    else {
        return None;
    };
    if iv_hw == 4 {
        return None;
    }
    Some((iv_hw, acc_hw, p1, p2))
}

pub(super) fn emit_vpmuludq_ymm(code: &mut Vec<u8>, dst: u8, s1: u8, s2: u8) {
    let b1 = (u8::from(dst < 8) << 7) | 0x40 | (u8::from(s2 < 8) << 5) | 0x01;
    let b2 = ((!s1 & 0x0f) << 3) | 0x05;
    let modrm = 0xc0 | ((dst & 7) << 3) | (s2 & 7);
    code.extend_from_slice(&[0xc4, b1, b2, 0xf4, modrm]);
}

pub(super) fn emit_vpsrlq_ymm_imm(code: &mut Vec<u8>, dst: u8, src: u8, imm: u8) {
    let b1 = 0xc1 | (u8::from(src < 8) << 5);
    let b2 = ((!dst & 0x0f) << 3) | 0x05;
    let modrm = 0xd0 | (src & 7);
    code.extend_from_slice(&[0xc4, b1, b2, 0x73, modrm, imm]);
}

pub(super) fn emit_vpsllq_ymm_imm(code: &mut Vec<u8>, dst: u8, src: u8, imm: u8) {
    let b1 = 0xc1 | (u8::from(src < 8) << 5);
    let b2 = ((!dst & 0x0f) << 3) | 0x05;
    let modrm = 0xf0 | (src & 7);
    code.extend_from_slice(&[0xc4, b1, b2, 0x73, modrm, imm]);
}

fn emit_dot_body_x64(code: &mut Vec<u8>, iv_hw: u8, p1_hw: u8, p2_hw: u8) {
    for k in 0..4u8 {
        emit_vmovdqu_sib(code, 4, p1_hw, iv_hw, k * 32);
        emit_vmovdqu_sib(code, 5, p2_hw, iv_hw, k * 32);
        emit_vpmuludq_ymm(code, 6, 4, 5);
        emit_vpsrlq_ymm_imm(code, 7, 4, 32);
        emit_vpsrlq_ymm_imm(code, 8, 5, 32);
        emit_vpmuludq_ymm(code, 7, 7, 5);
        emit_vpmuludq_ymm(code, 8, 4, 8);
        emit_vpaddq_ymm(code, 7, 7, 8);
        emit_vpsllq_ymm_imm(code, 7, 7, 32);
        emit_vpaddq_ymm(code, 6, 6, 7);
        emit_vpaddq_ymm(code, k, k, 6);
    }
    emit_alu_reg_imm32(code, 0, iv_hw, 16);
}

pub(super) fn try_emit_simd_dot_x64(
    f: &IrFunc, cand: &UnrollCand, st: &mut EmitStateX64<'_>, ctx: &FnCtxX64, opt: &X64FnOpt,
) -> Option<usize> {
    if !avx2_supported() { return None; }
    let body_slice = &f.insts[cand.body_start..cand.iv_step_start];
    let (iv_hw, acc_hw, p1, p2) = match_dot_i64(body_slice, cand.bounds.iv, cand.bounds.limit)?;
    let win64 = ctx.abi == OsAbi::Windows;
    let bound_reg = pick_bound_reg(body_slice, None, win64);
    if bound_reg.is_none() && !matches!(lookup_vloc(p2), Some(VLoc::Reg(r)) if r != 4 && r != 0) {
        return None;
    }
    st.label_offsets[cand.hdr_lbl.0 as usize] = st.code.len();
    if win64 { emit_win64_save_xmm(st.code, 4); }
    for d in 0..4u8 { emit_vpxor_ymm_zero(st.code, d); }
    let p1_hw = resolve_ptr_x64(st.code, ctx.local_stack_bytes, p1, 2);
    let p2_hw = resolve_ptr_x64(st.code, ctx.local_stack_bytes, p2, 0);
    let adj = if cand.body_lbl.is_some() { 15 } else { 16 };
    let pre_jo = bound_reg.and_then(|br| emit_preheader_bound(st.code, ctx.local_stack_bytes, opt, &cand.bounds, br, adj));
    let simd_hdr_off = st.code.len();
    let mut guard_disps = emit_unroll_guard(st.code, ctx.local_stack_bytes, opt, &cand.bounds, adj, bound_reg);
    if let Some(d) = pre_jo { guard_disps.push(d); }
    emit_dot_body_x64(st.code, iv_hw, p1_hw, p2_hw);
    let d_back = emit_jmp_placeholder(st.code);
    st.fixups.push(super::blob::Fixup::Rel32 { disp_pos: d_back, target_off: simd_hdr_off });
    let merge_off = st.code.len();
    for d in guard_disps { st.fixups.push(super::blob::Fixup::Rel32 { disp_pos: d, target_off: merge_off }); }
    emit_simd_merge(st.code, acc_hw);
    if win64 { emit_win64_restore_xmm(st.code, 4); }
    let scalar_off = st.code.len();
    emit_scalar_tail(f, cand, scalar_off, st, ctx, opt);
    Some(cand.end_idx)
}

pub(super) fn emit_i64_mul_ymm(code: &mut Vec<u8>, dst: u8, lhs: u8, rhs: u8) {
    emit_vpmuludq_ymm(code, 8, lhs, rhs);
    emit_vpsrlq_ymm_imm(code, 9, lhs, 32);
    emit_vpsrlq_ymm_imm(code, 10, rhs, 32);
    emit_vpmuludq_ymm(code, 9, 9, rhs);
    emit_vpmuludq_ymm(code, 10, lhs, 10);
    emit_vpaddq_ymm(code, 9, 9, 10);
    emit_vpsllq_ymm_imm(code, 9, 9, 32);
    emit_vpaddq_ymm(code, dst, 8, 9);
}
