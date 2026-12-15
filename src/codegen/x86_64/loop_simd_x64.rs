// SPDX-License-Identifier: Apache-2.0

use std::collections::HashMap;

use super::encoding::emit_jmp_placeholder;
use super::fast_emit::{emit_alu_reg_imm32, emit_alu_reg_reg, X64FnOpt};
use super::fn_prologue::FnCtxX64;
use super::loop_accum_x64::pick_bound_reg;
use super::loop_simd_expr_x64::{
    emit_arr_loop_body_x64, emit_arr_preheader_x64, emit_expr_preheader_x64, match_simd_reduce_x64,
    SimdReduceKind,
};
use super::loop_unroll_x64::{
    emit_preheader_bound, emit_scalar_tail, emit_unroll_guard, EmitStateX64, UnrollCand,
};
use super::module::OsAbi;
use super::regalloc_x64::{emit_load_vreg_x64, lookup_vloc};
use crate::ir::opt::regalloc::VLoc;
use crate::ir::{IrBinOp, IrFunc, VReg};

pub(super) fn avx2_supported() -> bool {
    #[cfg(target_arch = "x86_64")] { std::arch::is_x86_feature_detected!("avx2") }
    #[cfg(not(target_arch = "x86_64"))] { false }
}

pub(super) fn fma_supported() -> bool {
    #[cfg(target_arch = "x86_64")] { std::arch::is_x86_feature_detected!("fma") }
    #[cfg(not(target_arch = "x86_64"))] { false }
}

fn emit_vmovdqu_xmm_rsp(code: &mut Vec<u8>, load: bool, xmm: u8, disp: u8) {
    let op = if load { 0x6f } else { 0x7f };
    let modrm = 0x44 | ((xmm & 7) << 3);
    if xmm < 8 {
        code.extend_from_slice(&[0xc5, 0xfa, op, modrm, 0x24, disp]);
    } else {
        code.extend_from_slice(&[0xc4, 0x61, 0x7a, op, modrm, 0x24, disp]);
    }
}

pub(super) fn emit_win64_save_xmm(code: &mut Vec<u8>, count: u8) {
    assert!(count <= 7, "emit_win64_save_xmm count exceeds disp8 range");
    code.extend_from_slice(&[0x48, 0x83, 0xec, count * 16]);
    for i in 0..count {
        emit_vmovdqu_xmm_rsp(code, false, 6 + i, i * 16);
    }
}

pub(super) fn emit_win64_restore_xmm(code: &mut Vec<u8>, count: u8) {
    assert!(count <= 7, "emit_win64_restore_xmm count exceeds disp8 range");
    for i in 0..count {
        emit_vmovdqu_xmm_rsp(code, true, 6 + i, i * 16);
    }
    code.extend_from_slice(&[0x48, 0x83, 0xc4, count * 16]);
}

pub(super) fn resolve_ptr_x64(code: &mut Vec<u8>, stack: u32, ptr: VReg, scratch: u8) -> u8 {
    match lookup_vloc(ptr) {
        Some(VLoc::Reg(hw)) if hw != 4 => hw,
        _ => {
            emit_load_vreg_x64(code, stack, scratch, ptr);
            scratch
        }
    }
}

pub(super) fn emit_vpxor_ymm_zero(code: &mut Vec<u8>, d: u8) {
    let v = (!d & 0x0f) << 3;
    code.extend_from_slice(&[0xc5, 0x85 | v, 0xef, 0xc0 | ((d & 7) << 3) | (d & 7)]);
}

pub(super) fn emit_vpaddq_ymm(code: &mut Vec<u8>, dst: u8, s1: u8, s2: u8) {
    let b1 = (u8::from(dst < 8) << 7) | 0x40 | (u8::from(s2 < 8) << 5) | 0x01;
    let b2 = ((!s1 & 0x0f) << 3) | 0x05;
    let modrm = 0xc0 | ((dst & 7) << 3) | (s2 & 7);
    code.extend_from_slice(&[0xc4, b1, b2, 0xd4, modrm]);
}

pub(super) fn emit_vmovq_to_xmm(code: &mut Vec<u8>, xmm: u8, gpr: u8) {
    let b1 = (u8::from(xmm < 8) << 7) | 0x40 | (u8::from(gpr < 8) << 5) | 0x01;
    let modrm = 0xc0 | ((xmm & 7) << 3) | (gpr & 7);
    code.extend_from_slice(&[0xc4, b1, 0xf9, 0x6e, modrm]);
}

pub(super) fn emit_vmovq_to_gpr(code: &mut Vec<u8>, gpr: u8, xmm: u8) {
    let b1 = (u8::from(xmm < 8) << 7) | 0x40 | (u8::from(gpr < 8) << 5) | 0x01;
    let modrm = 0xc0 | ((xmm & 7) << 3) | (gpr & 7);
    code.extend_from_slice(&[0xc4, b1, 0xf9, 0x7e, modrm]);
}

pub(super) fn emit_vpbroadcastq_ymm(code: &mut Vec<u8>, dst: u8, src_xmm: u8) {
    let b1 = (u8::from(dst < 8) << 7) | 0x40 | (u8::from(src_xmm < 8) << 5) | 0x02;
    let modrm = 0xc0 | ((dst & 7) << 3) | (src_xmm & 7);
    code.extend_from_slice(&[0xc4, b1, 0x7d, 0x59, modrm]);
}

pub(super) fn emit_simd_preheader(code: &mut Vec<u8>, iv_hw: u8) {
    for d in 0..4u8 { emit_vpxor_ymm_zero(code, d); }
    code.extend_from_slice(&[0x6a, 0x03, 0x6a, 0x02, 0x6a, 0x01, 0x6a, 0x00]);
    code.extend_from_slice(&[0xc5, 0xfe, 0x6f, 0x24, 0x24]);
    code.extend_from_slice(&[0x48, 0x83, 0xc4, 0x20]);
    emit_vmovq_to_xmm(code, 9, iv_hw);
    emit_vpbroadcastq_ymm(code, 9, 9);
    emit_vpaddq_ymm(code, 4, 9, 4);
    super::fast_emit::emit_mov_imm_x64(code, 0, 4);
    emit_vmovq_to_xmm(code, 9, 0);
    emit_vpbroadcastq_ymm(code, 9, 9);
    for k in 5..8u8 { emit_vpaddq_ymm(code, k, k - 1, 9); }
    super::fast_emit::emit_mov_imm_x64(code, 0, 16);
    emit_vmovq_to_xmm(code, 8, 0);
    emit_vpbroadcastq_ymm(code, 8, 8);
}

fn emit_simd_loop_body(code: &mut Vec<u8>, iv_hw: u8) {
    for k in 0..4u8 { emit_vpaddq_ymm(code, k, k, k + 4); }
    for k in 4..8u8 { emit_vpaddq_ymm(code, k, k, 8); }
    emit_alu_reg_imm32(code, 0, iv_hw, 16);
}

pub(super) fn emit_simd_merge(code: &mut Vec<u8>, acc_hw: u8) {
    emit_vpaddq_ymm(code, 0, 0, 1);
    emit_vpaddq_ymm(code, 2, 2, 3);
    emit_vpaddq_ymm(code, 0, 0, 2);
    code.extend_from_slice(&[0xc4, 0xe3, 0x7d, 0x39, 0xc1, 0x01]);
    code.extend_from_slice(&[0xc5, 0xf9, 0xd4, 0xc1]);
    code.extend_from_slice(&[0xc5, 0xf9, 0x70, 0xc8, 0xee]);
    code.extend_from_slice(&[0xc5, 0xf9, 0xd4, 0xc1]);
    emit_vmovq_to_gpr(code, 0, 0);
    emit_alu_reg_reg(code, 0x01, acc_hw, 0);
    code.extend_from_slice(&[0xc5, 0xf8, 0x77]);
}

fn emit_reduce_preheader_x64(
    code: &mut Vec<u8>, stack: u32, iv_hw: u8, kind: SimdReduceKind,
) -> Option<u8> {
    match kind {
        SimdReduceKind::AddIv => { emit_simd_preheader(code, iv_hw); None }
        SimdReduceKind::AddExpr { op, c } => { emit_expr_preheader_x64(code, stack, iv_hw, op, c); None }
        SimdReduceKind::AddArrI64 { ptr } | SimdReduceKind::XorArrI64 { ptr }
        | SimdReduceKind::AndArrI64 { ptr } | SimdReduceKind::OrArrI64 { ptr } => {
            Some(emit_arr_preheader_x64(code, stack, ptr, matches!(kind, SimdReduceKind::AndArrI64 { .. })))
        }
    }
}

fn try_emit_simd_other_x64(
    f: &IrFunc, cand: &UnrollCand, consts: &HashMap<VReg, i64>,
    st: &mut EmitStateX64<'_>, ctx: &FnCtxX64, opt: &X64FnOpt,
) -> Option<usize> {
    super::loop_simd_dot_x64::try_emit_simd_dot_x64(f, cand, st, ctx, opt)
        .or_else(|| super::loop_simd_xor_x64::try_emit_simd_xor_x64(f, cand, consts, st, ctx, opt))
        .or_else(|| super::loop_simd_fp_x64::try_emit_simd_f64_x64(f, cand, st, ctx, opt))
        .or_else(|| super::loop_simd_f32_x64::try_emit_simd_f32_x64(f, cand, st, ctx, opt))
        .or_else(|| super::loop_simd_map_x64::try_emit_simd_map_x64(f, cand, st, ctx, opt))
        .or_else(|| super::loop_simd_unary_fma_x64::try_emit_simd_unary_fma_x64(f, cand, st, ctx, opt))
        .or_else(|| super::loop_simd_select_x64::try_emit_simd_select_x64(f, cand, consts, st, ctx, opt))
}

pub(super) fn try_emit_simd_reduce_x64(
    f: &IrFunc, cand: &UnrollCand, consts: &HashMap<VReg, i64>,
    st: &mut EmitStateX64<'_>, ctx: &FnCtxX64, opt: &X64FnOpt,
) -> Option<usize> {
    if !avx2_supported() { return None; }
    let body_slice = &f.insts[cand.body_start..cand.iv_step_start];
    let Some((iv_hw, acc_hw, kind)) = match_simd_reduce_x64(body_slice, cand.bounds.iv, cand.bounds.limit, consts) else {
        return try_emit_simd_other_x64(f, cand, consts, st, ctx, opt);
    };
    let bound_reg = pick_bound_reg(body_slice, None, ctx.abi == OsAbi::Windows);
    st.label_offsets[cand.hdr_lbl.0 as usize] = st.code.len();
    if ctx.abi == OsAbi::Windows { emit_win64_save_xmm(st.code, 4); }
    let ptr_base = emit_reduce_preheader_x64(st.code, ctx.local_stack_bytes, iv_hw, kind);
    let adj = if cand.body_lbl.is_some() { 15 } else { 16 };
    let pre_jo = bound_reg.and_then(|br| emit_preheader_bound(st.code, ctx.local_stack_bytes, opt, &cand.bounds, br, adj));
    let simd_hdr_off = st.code.len();
    let mut guard_disps = emit_unroll_guard(st.code, ctx.local_stack_bytes, opt, &cand.bounds, adj, bound_reg);
    if let Some(d) = pre_jo { guard_disps.push(d); }
    let bit_op = match kind {
        SimdReduceKind::XorArrI64 { .. } => Some(IrBinOp::BitXor), SimdReduceKind::AndArrI64 { .. } => Some(IrBinOp::BitAnd),
        SimdReduceKind::OrArrI64 { .. } => Some(IrBinOp::BitOr), _ => None,
    };
    match ptr_base {
        Some(base) => emit_arr_loop_body_x64(st.code, iv_hw, base, bit_op),
        None => emit_simd_loop_body(st.code, iv_hw),
    }
    let d_back = emit_jmp_placeholder(st.code);
    st.fixups.push(super::blob::Fixup::Rel32 { disp_pos: d_back, target_off: simd_hdr_off });
    let merge_off = st.code.len();
    for d in guard_disps { st.fixups.push(super::blob::Fixup::Rel32 { disp_pos: d, target_off: merge_off }); }
    if let Some(op) = bit_op { super::loop_simd_xor_x64::emit_bit_merge_x64(st.code, acc_hw, op); } else { emit_simd_merge(st.code, acc_hw); }
    if ctx.abi == OsAbi::Windows { emit_win64_restore_xmm(st.code, 4); }
    emit_scalar_tail(f, cand, st.code.len(), st, ctx, opt);
    Some(cand.end_idx)
}
