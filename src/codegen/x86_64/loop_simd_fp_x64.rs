// SPDX-License-Identifier: Apache-2.0

use super::encoding::emit_jmp_placeholder;
use super::fast_emit::{emit_alu_reg_imm32, X64FnOpt};
use super::fn_prologue::FnCtxX64;
use super::loop_accum_x64::pick_bound_reg;
use super::loop_simd_x64::{
    avx2_supported, emit_vmovq_to_gpr, emit_vmovq_to_xmm, emit_win64_restore_xmm,
    emit_win64_save_xmm, resolve_ptr_x64,
};
use super::loop_unroll_x64::{
    emit_preheader_bound, emit_scalar_tail, emit_unroll_guard, EmitStateX64, UnrollCand,
};
use super::module::OsAbi;
use super::regalloc_x64::{emit_load_vreg_x64, lookup_vloc};
use crate::codegen::simd_map_match::{PtrSrc, SimdMapKind};
use crate::ir::opt::regalloc::VLoc;
use crate::ir::{Inst, IrFloatOp, IrFunc, ScalarKind, VReg};

fn match_f64_load_add(body: &[Inst], iv: VReg, limit: VReg) -> Option<(u8, u8, u8)> {
    let Inst::LoadElem { dst: elem, ptr, idx, kind: ScalarKind::F64 } = *body.first()? else {
        return None;
    };
    if idx != iv || ptr == iv || ptr == limit || elem == iv || elem == limit || elem == ptr {
        return None;
    }
    let &Inst::FloatBinOp { op: IrFloatOp::Add, dst, lhs, rhs } = body.get(1)? else {
        return None;
    };
    let acc = match body.len() {
        2 => dst,
        3 => match body[2] {
            Inst::Mov { dst: md, src: ms } if ms == dst => md,
            _ => return None,
        },
        _ => return None,
    };
    if acc == iv || acc == limit || acc == ptr || acc == elem {
        return None;
    }
    if !((lhs == acc && rhs == elem) || (rhs == acc && lhs == elem)) {
        return None;
    }
    let (Some(VLoc::Reg(iv_hw)), Some(VLoc::Reg(acc_hw)), Some(VLoc::Reg(ptr_hw))) =
        (lookup_vloc(iv), lookup_vloc(acc), lookup_vloc(ptr))
    else {
        return None;
    };
    if iv_hw == 4 || ptr_hw == 4 {
        return None;
    }
    Some((iv_hw, acc_hw, ptr_hw))
}

pub(super) fn emit_vxorpd_ymm_zero(code: &mut Vec<u8>, d: u8) {
    let v = (!d & 0x0f) << 3;
    code.extend_from_slice(&[0xc5, 0x85 | v, 0x57, 0xc0 | ((d & 7) << 3) | (d & 7)]);
}

pub(super) fn emit_vmovupd_load_sib(code: &mut Vec<u8>, dst: u8, ptr_hw: u8, iv_hw: u8, disp: i8) {
    let b1 = (u8::from(dst < 8) << 7) | (u8::from(iv_hw < 8) << 6) | (u8::from(ptr_hw < 8) << 5) | 0x01;
    let need_disp = disp != 0 || (ptr_hw & 7) == 5;
    let mod_bits = if need_disp { 0x40 } else { 0x00 };
    let modrm = mod_bits | ((dst & 7) << 3) | 0x04;
    let sib = 0xc0 | ((iv_hw & 7) << 3) | (ptr_hw & 7);
    code.extend_from_slice(&[0xc4, b1, 0x7d, 0x10, modrm, sib]);
    if need_disp {
        code.push(disp as u8);
    }
}

pub(super) fn emit_vaddpd_ymm(code: &mut Vec<u8>, dst: u8, s1: u8, s2: u8) {
    let b1 = (u8::from(dst < 8) << 7) | 0x40 | (u8::from(s2 < 8) << 5) | 0x01;
    let b2 = ((!s1 & 0x0f) << 3) | 0x05;
    let modrm = 0xc0 | ((dst & 7) << 3) | (s2 & 7);
    code.extend_from_slice(&[0xc4, b1, b2, 0x58, modrm]);
}

fn emit_f64_simd_body(code: &mut Vec<u8>, iv_hw: u8, ptr_hw: u8) {
    for k in 0..4u8 {
        emit_vmovupd_load_sib(code, k + 4, ptr_hw, iv_hw, (k as i8) * 32);
    }
    for k in 0..4u8 {
        emit_vaddpd_ymm(code, k, k, k + 4);
    }
    emit_alu_reg_imm32(code, 0, iv_hw, 16);
}

pub(super) fn emit_f64_simd_merge(code: &mut Vec<u8>, acc_hw: u8) {
    emit_vaddpd_ymm(code, 0, 0, 1);
    emit_vaddpd_ymm(code, 2, 2, 3);
    emit_vaddpd_ymm(code, 0, 0, 2);
    code.extend_from_slice(&[0xc4, 0xe3, 0x7d, 0x19, 0xc1, 0x01]); // vextractf128 xmm1, ymm0, 1
    code.extend_from_slice(&[0xc5, 0xf9, 0x58, 0xc1]);             // vaddpd xmm0, xmm0, xmm1
    code.extend_from_slice(&[0xc4, 0xe3, 0x79, 0x05, 0xc8, 0x01]); // vpermilpd xmm1, xmm0, 1
    code.extend_from_slice(&[0xc5, 0xfb, 0x58, 0xc1]);             // vaddsd xmm0, xmm0, xmm1
    emit_vmovq_to_xmm(code, 1, acc_hw);
    code.extend_from_slice(&[0xc5, 0xf3, 0x58, 0xc0]);             // vaddsd xmm0, xmm1, xmm0
    emit_vmovq_to_gpr(code, acc_hw, 0);
    code.extend_from_slice(&[0xc5, 0xf8, 0x77]);                   // vzeroupper
}

pub(super) fn try_emit_simd_f64_x64(
    f: &IrFunc, cand: &UnrollCand, st: &mut EmitStateX64<'_>, ctx: &FnCtxX64, opt: &X64FnOpt,
) -> Option<usize> {
    if !avx2_supported() { return None; }
    let body_slice = &f.insts[cand.body_start..cand.iv_step_start];
    let Some((iv_hw, acc_hw, ptr_hw)) = match_f64_load_add(body_slice, cand.bounds.iv, cand.bounds.limit) else {
        return super::loop_simd_fp_dot_x64::try_emit_simd_f64_dot_x64(f, cand, st, ctx, opt);
    };
    let bound_reg = pick_bound_reg(body_slice, None, ctx.abi == OsAbi::Windows);
    st.label_offsets[cand.hdr_lbl.0 as usize] = st.code.len();
    if ctx.abi == OsAbi::Windows { emit_win64_save_xmm(st.code, 4); }
    for d in 0..4u8 { emit_vxorpd_ymm_zero(st.code, d); }
    let adj = if cand.body_lbl.is_some() { 15 } else { 16 };
    let pre_jo = bound_reg.and_then(|br| emit_preheader_bound(st.code, ctx.local_stack_bytes, opt, &cand.bounds, br, adj));
    let simd_hdr_off = st.code.len();
    let mut guard_disps = emit_unroll_guard(st.code, ctx.local_stack_bytes, opt, &cand.bounds, adj, bound_reg);
    if let Some(d) = pre_jo { guard_disps.push(d); }
    emit_f64_simd_body(st.code, iv_hw, ptr_hw);
    let d_back = emit_jmp_placeholder(st.code);
    st.fixups.push(super::blob::Fixup::Rel32 { disp_pos: d_back, target_off: simd_hdr_off });
    let merge_off = st.code.len();
    for d in guard_disps { st.fixups.push(super::blob::Fixup::Rel32 { disp_pos: d, target_off: merge_off }); }
    emit_f64_simd_merge(st.code, acc_hw);
    if ctx.abi == OsAbi::Windows { emit_win64_restore_xmm(st.code, 4); }
    let scalar_off = st.code.len();
    emit_scalar_tail(f, cand, scalar_off, st, ctx, opt);
    Some(cand.end_idx)
}

pub(super) fn emit_vmov_sib_x64(
    code: &mut Vec<u8>, kind: SimdMapKind, is_store: bool, reg_iv: (u8, u8), base: u8, disp: i8,
) {
    let (ymm_reg, iv_hw) = reg_iv;
    let b1 = (u8::from(ymm_reg < 8) << 7) | (u8::from(iv_hw < 8) << 6) | (u8::from(base < 8) << 5) | 0x01;
    let (pp, op) = match (kind, is_store) {
        (SimdMapKind::I64 | SimdMapKind::I32, false) => (0x7e, 0x6f),
        (SimdMapKind::I64 | SimdMapKind::I32, true) => (0x7e, 0x7f),
        (SimdMapKind::F64, false) => (0x7d, 0x10), (SimdMapKind::F64, true) => (0x7d, 0x11),
        (SimdMapKind::F32, false) => (0x7c, 0x10), (SimdMapKind::F32, true) => (0x7c, 0x11),
    };
    let (need_disp, sib_sc) = (disp != 0 || (base & 7) == 5, if kind.is_32() { 0x80 } else { 0xc0 });
    let modrm = (if need_disp { 0x40 } else { 0x00 }) | ((ymm_reg & 7) << 3) | 0x04;
    code.extend_from_slice(&[0xc4, b1, pp, op, modrm, sib_sc | ((iv_hw & 7) << 3) | (base & 7)]);
    if need_disp { code.push(disp as u8); }
}

pub(super) fn emit_vex_256_0f(code: &mut Vec<u8>, pp66: bool, op: u8, dst: u8, s1: u8, s2: u8) {
    let b1 = (u8::from(dst < 8) << 7) | 0x40 | (u8::from(s2 < 8) << 5) | 0x01;
    let b2 = ((!s1 & 0x0f) << 3) | if pp66 { 0x05 } else { 0x04 };
    code.extend_from_slice(&[0xc4, b1, b2, op, 0xc0 | ((dst & 7) << 3) | (s2 & 7)]);
}

pub(super) fn load_ptr_src_x64(code: &mut Vec<u8>, stack: u32, src: PtrSrc, scratch: u8, force: bool) -> u8 {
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
