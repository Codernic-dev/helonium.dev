// SPDX-License-Identifier: Apache-2.0

use super::blob::Fixup;
use super::encoding::emit_jmp_placeholder;
use super::fast_emit::{emit_alu_reg_imm32, emit_alu_reg_reg, emit_mov_imm_x64, X64FnOpt};
use super::fn_prologue::FnCtxX64;
use super::loop_accum_x64::pick_bound_reg;
use super::loop_simd_dot_x64::{emit_vpmuludq_ymm, emit_vpsllq_ymm_imm, emit_vpsrlq_ymm_imm};
use super::loop_simd_x64::{
    avx2_supported, emit_vpaddq_ymm, emit_win64_restore_xmm, emit_win64_save_xmm, resolve_ptr_x64,
};
use super::loop_unroll_x64::{
    emit_preheader_bound, emit_scalar_tail, emit_unroll_guard, EmitStateX64, LoopBounds, UnrollCand,
};
use super::module::OsAbi;
use super::regalloc_x64::{emit_load_vreg_x64, lookup_vloc};
use crate::codegen::simd_map_match::{
    match_simd_map_loop, PtrSrc, SimdMapKind, SimdMapMatch, SimdMapOp,
};
use crate::ir::opt::regalloc::VLoc;
use crate::ir::{IrBinOp, IrFunc, VReg};

fn emit_vmov_sib_x64(
    code: &mut Vec<u8>, kind: SimdMapKind, is_store: bool, reg_iv: (u8, u8), base: u8, disp: i8,
) {
    let (ymm_reg, iv_hw) = reg_iv;
    let b1 = (u8::from(ymm_reg < 8) << 7) | (u8::from(iv_hw < 8) << 6) | (u8::from(base < 8) << 5) | 0x01;
    let (pp, op) = match (kind, is_store) {
        (SimdMapKind::I64, false) => (0x7e, 0x6f), (SimdMapKind::I64, true) => (0x7e, 0x7f),
        (SimdMapKind::F64, false) => (0x7d, 0x10), (SimdMapKind::F64, true) => (0x7d, 0x11),
        (SimdMapKind::F32, false) => (0x7c, 0x10), (SimdMapKind::F32, true) => (0x7c, 0x11),
    };
    let (need_disp, sib_sc) = (disp != 0 || (base & 7) == 5, if kind == SimdMapKind::F32 { 0x80 } else { 0xc0 });
    let modrm = (if need_disp { 0x40 } else { 0x00 }) | ((ymm_reg & 7) << 3) | 0x04;
    code.extend_from_slice(&[0xc4, b1, pp, op, modrm, sib_sc | ((iv_hw & 7) << 3) | (base & 7)]);
    if need_disp { code.push(disp as u8); }
}

fn emit_vex_256_0f(code: &mut Vec<u8>, pp66: bool, op: u8, dst: u8, s1: u8, s2: u8) {
    let b1 = (u8::from(dst < 8) << 7) | 0x40 | (u8::from(s2 < 8) << 5) | 0x01;
    let b2 = ((!s1 & 0x0f) << 3) | if pp66 { 0x05 } else { 0x04 };
    code.extend_from_slice(&[0xc4, b1, b2, op, 0xc0 | ((dst & 7) << 3) | (s2 & 7)]);
}

fn emit_i64_mul_ymm(code: &mut Vec<u8>, dst: u8, lhs: u8, rhs: u8) {
    emit_vpmuludq_ymm(code, 8, lhs, rhs);
    emit_vpsrlq_ymm_imm(code, 9, lhs, 32);
    emit_vpsrlq_ymm_imm(code, 10, rhs, 32);
    emit_vpmuludq_ymm(code, 9, 9, rhs);
    emit_vpmuludq_ymm(code, 10, lhs, 10);
    emit_vpaddq_ymm(code, 9, 9, 10);
    emit_vpsllq_ymm_imm(code, 9, 9, 32);
    emit_vpaddq_ymm(code, dst, 8, 9);
}

fn load_ptr_src_x64(code: &mut Vec<u8>, stack: u32, src: PtrSrc, scratch: u8, force: bool) -> u8 {
    match src {
        PtrSrc::Direct(v) if force => { emit_load_vreg_x64(code, stack, scratch, v); scratch }
        PtrSrc::Direct(v) => resolve_ptr_x64(code, stack, v, scratch),
        PtrSrc::Load64 { base, offset } => {
            let bh = resolve_ptr_x64(code, stack, base, scratch);
            let rex = 0x48 | if scratch >= 8 { 4 } else { 0 } | u8::from(bh >= 8);
            code.extend_from_slice(&[rex, 0x8b, 0x80 | ((scratch & 7) << 3) | (bh & 7)]);
            if (bh & 7) == 4 { code.push(0x24); }
            code.extend_from_slice(&offset.to_le_bytes());
            scratch
        }
    }
}

fn emit_span_bytes_x64(
    code: &mut Vec<u8>, stack: u32, opt: &X64FnOpt, b: &LoopBounds, iv_hw: u8, elem_bytes: u8, disps: &mut Vec<usize>,
) {
    if let Some(&c) = opt.elided_consts.get(&b.limit) { emit_mov_imm_x64(code, 9, c); }
    else { emit_load_vreg_x64(code, stack, 9, b.limit); }
    emit_alu_reg_reg(code, 0x29, 9, iv_hw);
    code.extend_from_slice(&[0x0f, 0x80, 0, 0, 0, 0]);
    disps.push(code.len() - 4);
    if b.cmp_op == IrBinOp::Le {
        emit_alu_reg_imm32(code, 0, 9, 1);
        code.extend_from_slice(&[0x0f, 0x80, 0, 0, 0, 0]);
        disps.push(code.len() - 4);
    }
    code.extend_from_slice(&[0x4d, 0x6b, 0xc9, elem_bytes, 0x0f, 0x80, 0, 0, 0, 0]);
    disps.push(code.len() - 4);
}

fn emit_alias_pair_x64(code: &mut Vec<u8>, stack: u32, other: PtrSrc, pc_hw: u8, disps: &mut Vec<usize>) {
    load_ptr_src_x64(code, stack, other, 0, true);
    emit_alu_reg_reg(code, 0x29, 0, pc_hw);
    let jz_pos = code.len();
    code.extend_from_slice(&[0x74, 0]);
    let jae_pos = code.len();
    code.extend_from_slice(&[0x73, 0, 0x48, 0xf7, 0xd8]);
    let cmp_off = code.len();
    code[jae_pos + 1] = (cmp_off - (jae_pos + 2)) as u8;
    emit_alu_reg_reg(code, 0x39, 0, 9);
    code.extend_from_slice(&[0x0f, 0x82, 0, 0, 0, 0]);
    disps.push(code.len() - 4);
    let ok_off = code.len();
    code[jz_pos + 1] = (ok_off - (jz_pos + 2)) as u8;
}

fn emit_slot_alias_x64(
    code: &mut Vec<u8>, stack: u32, slot: (VReg, i32), pc_hw: u8, iv_hw: u8, is_f32: bool, disps: &mut Vec<usize>,
) {
    let (base, offset) = slot;
    emit_load_vreg_x64(code, stack, 0, base);
    emit_alu_reg_imm32(code, 0, 0, offset);
    let rex = 0x48 | (u8::from(iv_hw >= 8) << 1) | u8::from(pc_hw >= 8);
    let (need_disp, sib_sc) = ((pc_hw & 7) == 5, if is_f32 { 0x80 } else { 0xc0 });
    code.extend_from_slice(&[rex, 0x8d, if need_disp { 0x4c } else { 0x0c }, sib_sc | ((iv_hw & 7) << 3) | (pc_hw & 7)]);
    if need_disp { code.push(0); }
    emit_alu_reg_reg(code, 0x29, 0, 1);
    emit_alu_reg_reg(code, 0x39, 0, 9);
    code.extend_from_slice(&[0x0f, 0x82, 0, 0, 0, 0]);
    disps.push(code.len() - 4);
    emit_load_vreg_x64(code, stack, 0, base);
    emit_alu_reg_imm32(code, 0, 0, offset);
    emit_alu_reg_reg(code, 0x29, 1, 0);
    emit_alu_reg_imm32(code, 7, 1, 8);
    code.extend_from_slice(&[0x0f, 0x82, 0, 0, 0, 0]);
    disps.push(code.len() - 4);
}

fn emit_map_body_x64(code: &mut Vec<u8>, m: SimdMapMatch, ptrs: [u8; 3], iv_hw: u8) {
    let ([pa_hw, pb_hw, pc_hw], is_f32) = (ptrs, m.kind == SimdMapKind::F32);
    for k in 0..4u8 {
        emit_vmov_sib_x64(code, m.kind, false, (k, iv_hw), pa_hw, (k as i8) * 32);
        emit_vmov_sib_x64(code, m.kind, false, (k + 4, iv_hw), pb_hw, (k as i8) * 32);
    }
    let vex_op = match (m.kind, m.op) {
        (SimdMapKind::I64, SimdMapOp::Add) => Some(0xd4),
        (SimdMapKind::I64, SimdMapOp::Sub) => Some(0xfb),
        (SimdMapKind::I64, SimdMapOp::BitAnd) => Some(0xdb),
        (SimdMapKind::I64, SimdMapOp::BitOr) => Some(0xeb),
        (SimdMapKind::I64, SimdMapOp::BitXor) => Some(0xef),
        (SimdMapKind::F64 | SimdMapKind::F32, SimdMapOp::Add) => Some(0x58),
        (SimdMapKind::F64 | SimdMapKind::F32, SimdMapOp::Sub) => Some(0x5c),
        (SimdMapKind::F64 | SimdMapKind::F32, SimdMapOp::Mul) => Some(0x59),
        _ => None,
    };
    for k in 0..4u8 {
        if let Some(op) = vex_op { emit_vex_256_0f(code, !is_f32, op, k, k, k + 4); }
        else { emit_i64_mul_ymm(code, k, k, k + 4); }
    }
    for k in 0..4u8 { emit_vmov_sib_x64(code, m.kind, true, (k, iv_hw), pc_hw, (k as i8) * 32); }
    emit_alu_reg_imm32(code, 0, iv_hw, if is_f32 { 32 } else { 16 });
}

fn check_alias_and_resolve_x64(
    code: &mut Vec<u8>, stack: u32, opt: &X64FnOpt, cand: &UnrollCand,
    m: SimdMapMatch, iv_hw: u8, disps: &mut Vec<usize>,
) -> [u8; 3] {
    let (pc_hw, is_f32) = (load_ptr_src_x64(code, stack, m.dst_ptr, 2, false), m.kind == SimdMapKind::F32);
    emit_span_bytes_x64(code, stack, opt, &cand.bounds, iv_hw, if is_f32 { 4 } else { 8 }, disps);
    if m.lhs_ptr != m.dst_ptr { emit_alias_pair_x64(code, stack, m.lhs_ptr, pc_hw, disps); }
    if m.rhs_ptr != m.dst_ptr && m.rhs_ptr != m.lhs_ptr { emit_alias_pair_x64(code, stack, m.rhs_ptr, pc_hw, disps); }
    for ps in [m.lhs_ptr, m.rhs_ptr, m.dst_ptr] {
        if let PtrSrc::Load64 { base, offset } = ps { emit_slot_alias_x64(code, stack, (base, offset), pc_hw, iv_hw, is_f32, disps); }
    }
    let pa_hw = if m.lhs_ptr == m.dst_ptr { pc_hw } else { load_ptr_src_x64(code, stack, m.lhs_ptr, 0, false) };
    let pb_hw = if m.rhs_ptr == m.lhs_ptr { pa_hw }
        else if m.rhs_ptr == m.dst_ptr { pc_hw }
        else { load_ptr_src_x64(code, stack, m.rhs_ptr, 1, false) };
    [pa_hw, pb_hw, pc_hw]
}

pub(super) fn try_emit_simd_map_x64(
    f: &IrFunc, cand: &UnrollCand, st: &mut EmitStateX64<'_>, ctx: &FnCtxX64, opt: &X64FnOpt,
) -> Option<usize> {
    if !avx2_supported() { return None; }
    let m = match_simd_map_loop(f, cand.body_start, cand.iv_step_start, cand.bounds.iv, cand.bounds.limit)?;
    let Some(VLoc::Reg(iv_hw)) = lookup_vloc(cand.bounds.iv) else { return None; };
    if iv_hw == 4 { return None; }
    let win64 = ctx.abi == OsAbi::Windows;
    let br = pick_bound_reg(&f.insts[cand.body_start..cand.iv_step_start], None, win64).filter(|&r| r != 9)?;
    let is_f32 = m.kind == SimdMapKind::F32;
    let xmm_cnt = if is_f32 || (m.kind == SimdMapKind::I64 && m.op == SimdMapOp::Mul) { 5 } else { 2 };
    st.label_offsets[cand.hdr_lbl.0 as usize] = st.code.len();
    if win64 { emit_win64_save_xmm(st.code, xmm_cnt); }
    let step = if is_f32 { 32 } else { 16 };
    let adj = if cand.body_lbl.is_some() { step - 1 } else { step };
    let mut guard_disps = Vec::new();
    if let Some(d) = emit_preheader_bound(st.code, ctx.local_stack_bytes, opt, &cand.bounds, br, adj) { guard_disps.push(d); }
    guard_disps.extend(emit_unroll_guard(st.code, ctx.local_stack_bytes, opt, &cand.bounds, adj, Some(br)));
    let ptrs = check_alias_and_resolve_x64(st.code, ctx.local_stack_bytes, opt, cand, m, iv_hw, &mut guard_disps);
    let simd_hdr_off = st.code.len();
    guard_disps.extend(emit_unroll_guard(st.code, ctx.local_stack_bytes, opt, &cand.bounds, adj, Some(br)));
    emit_map_body_x64(st.code, m, ptrs, iv_hw);
    let d_back = emit_jmp_placeholder(st.code);
    st.fixups.push(Fixup::Rel32 { disp_pos: d_back, target_off: simd_hdr_off });
    let merge_off = st.code.len();
    for d in guard_disps { st.fixups.push(Fixup::Rel32 { disp_pos: d, target_off: merge_off }); }
    st.code.extend_from_slice(&[0xc5, 0xf8, 0x77]);
    if win64 { emit_win64_restore_xmm(st.code, xmm_cnt); }
    emit_scalar_tail(f, cand, st.code.len(), st, ctx, opt);
    Some(cand.end_idx)
}
