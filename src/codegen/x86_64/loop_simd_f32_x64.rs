// SPDX-License-Identifier: Apache-2.0

use super::blob::Fixup;
use super::encoding::emit_jmp_placeholder;
use super::fast_emit::{emit_alu_reg_imm32, X64FnOpt};
use super::fn_prologue::FnCtxX64;
use super::loop_accum_x64::pick_bound_reg;
use super::loop_simd_x64::{
    avx2_supported, emit_win64_restore_xmm, emit_win64_save_xmm, fma_supported, resolve_ptr_x64,
};
use super::loop_unroll_x64::{
    emit_preheader_bound, emit_scalar_tail, emit_unroll_guard, EmitStateX64, UnrollCand,
};
use super::module::OsAbi;
use super::regalloc_x64::{emit_load_vreg_x64, emit_store_vreg_x64, lookup_vloc};
use crate::codegen::f32_match::{match_f32_reduce_ir, F32ReduceKind};
use crate::codegen::minmax_match::MinMaxOp;
use crate::ir::opt::regalloc::VLoc;
use crate::ir::{IrFunc, VReg};

fn emit_vxorps_ymm_zero(code: &mut Vec<u8>, d: u8) {
    let v = (!d & 0x0f) << 3;
    code.extend_from_slice(&[0xc5, 0x84 | v, 0x57, 0xc0 | ((d & 7) << 3) | (d & 7)]);
}

fn emit_vbroadcastss_ymm(code: &mut Vec<u8>, dst: u8, src_xmm: u8) {
    let b1 = (u8::from(dst < 8) << 7) | 0x40 | (u8::from(src_xmm < 8) << 5) | 0x02;
    code.extend_from_slice(&[0xc4, b1, 0x7d, 0x18, 0xc0 | ((dst & 7) << 3) | (src_xmm & 7)]);
}

fn emit_vmovd_to_xmm(code: &mut Vec<u8>, xmm: u8, gpr: u8) {
    let b1 = (u8::from(xmm < 8) << 7) | 0x40 | (u8::from(gpr < 8) << 5) | 0x01;
    code.extend_from_slice(&[0xc4, b1, 0x79, 0x6e, 0xc0 | ((xmm & 7) << 3) | (gpr & 7)]);
}

fn emit_vmovd_to_gpr(code: &mut Vec<u8>, gpr: u8, xmm: u8) {
    let b1 = (u8::from(xmm < 8) << 7) | 0x40 | (u8::from(gpr < 8) << 5) | 0x01;
    code.extend_from_slice(&[0xc4, b1, 0x79, 0x7e, 0xc0 | ((xmm & 7) << 3) | (gpr & 7)]);
}

fn emit_vmovups_load_sib(code: &mut Vec<u8>, dst: u8, ptr_hw: u8, iv_hw: u8, disp: i8) {
    let b1 = (u8::from(dst < 8) << 7) | (u8::from(iv_hw < 8) << 6) | (u8::from(ptr_hw < 8) << 5) | 0x01;
    let need_disp = disp != 0 || (ptr_hw & 7) == 5;
    let modrm = (if need_disp { 0x40 } else { 0x00 }) | ((dst & 7) << 3) | 0x04;
    let sib = 0x80 | ((iv_hw & 7) << 3) | (ptr_hw & 7);
    code.extend_from_slice(&[0xc4, b1, 0x7c, 0x10, modrm, sib]);
    if need_disp {
        code.push(disp as u8);
    }
}

fn emit_ps_ymm(code: &mut Vec<u8>, opc: u8, dst: u8, s1: u8, s2: u8) {
    let b1 = (u8::from(dst < 8) << 7) | 0x40 | (u8::from(s2 < 8) << 5) | 0x01;
    let b2 = ((!s1 & 0x0f) << 3) | 0x04;
    code.extend_from_slice(&[0xc4, b1, b2, opc, 0xc0 | ((dst & 7) << 3) | (s2 & 7)]);
}

fn emit_vfmadd231ps_ymm(code: &mut Vec<u8>, dst: u8, s1: u8, s2: u8) {
    let b1 = (u8::from(dst < 8) << 7) | 0x40 | (u8::from(s2 < 8) << 5) | 0x02;
    let b2 = ((!s1 & 0x0f) << 3) | 0x05;
    code.extend_from_slice(&[0xc4, b1, b2, 0xb8, 0xc0 | ((dst & 7) << 3) | (s2 & 7)]);
}

fn resolve_dot_ptrs_x64(code: &mut Vec<u8>, stack: u32, pa: VReg, pb: VReg) -> (u8, u8) {
    if pa == pb {
        let r = resolve_ptr_x64(code, stack, pa, 2);
        return (r, r);
    }
    match (lookup_vloc(pa), lookup_vloc(pb)) {
        (_, Some(VLoc::Reg(rb))) if rb != 4 => (resolve_ptr_x64(code, stack, pa, if rb == 2 { 0 } else { 2 }), rb),
        (Some(VLoc::Reg(ra)), _) if ra != 4 => (ra, resolve_ptr_x64(code, stack, pb, if ra == 0 { 2 } else { 0 })),
        _ => (resolve_ptr_x64(code, stack, pa, 2), resolve_ptr_x64(code, stack, pb, 0)),
    }
}

fn emit_f32_preheader_x64(code: &mut Vec<u8>, stack: u32, kind: F32ReduceKind) -> (u8, u8) {
    match kind {
        F32ReduceKind::Sum { ptr, .. } => {
            for d in 0..4u8 { emit_vxorps_ymm_zero(code, d); }
            (resolve_ptr_x64(code, stack, ptr, 2), 0)
        }
        F32ReduceKind::Dot { pa, pb, .. } => {
            for d in 0..4u8 { emit_vxorps_ymm_zero(code, d); }
            resolve_dot_ptrs_x64(code, stack, pa, pb)
        }
        F32ReduceKind::MinMax { ptr, acc, .. } => {
            emit_load_vreg_x64(code, stack, 0, acc);
            emit_vmovd_to_xmm(code, 0, 0);
            for d in (0..4u8).rev() { emit_vbroadcastss_ymm(code, d, 0); }
            (resolve_ptr_x64(code, stack, ptr, 2), 0)
        }
    }
}

fn emit_f32_body_x64(code: &mut Vec<u8>, iv_hw: u8, p0: u8, p1: u8, kind: F32ReduceKind, use_fma: bool) {
    match kind {
        F32ReduceKind::Sum { .. } => {
            for k in 0..4u8 { emit_vmovups_load_sib(code, k + 4, p0, iv_hw, (k as i8) * 32); }
            for k in 0..4u8 { emit_ps_ymm(code, 0x58, k, k, k + 4); }
        }
        F32ReduceKind::MinMax { op, .. } => {
            let opc = if op == MinMaxOp::Min { 0x5d } else { 0x5f };
            for k in 0..4u8 { emit_vmovups_load_sib(code, k + 4, p0, iv_hw, (k as i8) * 32); }
            for k in 0..4u8 { emit_ps_ymm(code, opc, k, k + 4, k); }
        }
        F32ReduceKind::Dot { .. } => {
            for k in 0..4u8 {
                emit_vmovups_load_sib(code, 4, p0, iv_hw, (k as i8) * 32);
                emit_vmovups_load_sib(code, 5, p1, iv_hw, (k as i8) * 32);
                if use_fma {
                    emit_vfmadd231ps_ymm(code, k, 4, 5);
                } else {
                    emit_ps_ymm(code, 0x59, 4, 4, 5);
                    emit_ps_ymm(code, 0x58, k, k, 4);
                }
            }
        }
    }
    emit_alu_reg_imm32(code, 0, iv_hw, 32);
}

fn emit_f32_merge_x64(code: &mut Vec<u8>, stack: u32, kind: F32ReduceKind) {
    let (opc, acc, add_init) = match kind {
        F32ReduceKind::Sum { acc, .. } | F32ReduceKind::Dot { acc, .. } => (0x58, acc, true),
        F32ReduceKind::MinMax { op: MinMaxOp::Min, acc, .. } => (0x5d, acc, false),
        F32ReduceKind::MinMax { op: MinMaxOp::Max, acc, .. } => (0x5f, acc, false),
    };
    emit_ps_ymm(code, opc, 0, 1, 0);
    emit_ps_ymm(code, opc, 2, 3, 2);
    emit_ps_ymm(code, opc, 0, 2, 0);
    code.extend_from_slice(&[0xc4, 0xe3, 0x7d, 0x19, 0xc1, 0x01]);
    code.extend_from_slice(&[0xc5, 0xf0, opc, 0xc0]);
    code.extend_from_slice(&[0xc5, 0xf8, 0xc6, 0xc8, 0x4e]);
    code.extend_from_slice(&[0xc5, 0xf0, opc, 0xc0]);
    code.extend_from_slice(&[0xc5, 0xf8, 0xc6, 0xc8, 0x01]);
    code.extend_from_slice(&[0xc5, 0xf2, opc, 0xc0]);
    if add_init {
        emit_load_vreg_x64(code, stack, 0, acc);
        emit_vmovd_to_xmm(code, 1, 0);
        code.extend_from_slice(&[0xc5, 0xf2, 0x58, 0xc0]);
    }
    emit_vmovd_to_gpr(code, 0, 0);
    emit_store_vreg_x64(code, stack, acc, 0);
    code.extend_from_slice(&[0xc5, 0xf8, 0x77]);
}

pub(super) fn try_emit_simd_f32_x64(
    f: &IrFunc, cand: &UnrollCand, st: &mut EmitStateX64<'_>, ctx: &FnCtxX64, opt: &X64FnOpt,
) -> Option<usize> {
    if !avx2_supported() { return None; }
    let hdr_idx = if cand.body_lbl.is_some() { cand.body_start - 4 } else { cand.body_start - 1 };
    let kind = match_f32_reduce_ir(f, hdr_idx, cand.body_start, cand.iv_step_start, cand.bounds.iv, cand.bounds.limit)?;
    let Some(VLoc::Reg(iv_hw)) = lookup_vloc(cand.bounds.iv) else { return None; };
    if iv_hw == 4 { return None; }
    let body_slice = &f.insts[cand.body_start..cand.iv_step_start];
    let bound_reg = pick_bound_reg(body_slice, None, ctx.abi == OsAbi::Windows);
    if bound_reg.is_none() {
        if let F32ReduceKind::Dot { pa, pb, .. } = kind {
            if pa != pb && !matches!(lookup_vloc(pb), Some(VLoc::Reg(r)) if r != 4 && r != 0) { return None; }
        }
    }
    st.label_offsets[cand.hdr_lbl.0 as usize] = st.code.len();
    if ctx.abi == OsAbi::Windows { emit_win64_save_xmm(st.code, 2); }
    let (p0, p1) = emit_f32_preheader_x64(st.code, ctx.local_stack_bytes, kind);
    let adj = if cand.body_lbl.is_some() { 31 } else { 32 };
    let pre_jo = bound_reg.and_then(|br| emit_preheader_bound(st.code, ctx.local_stack_bytes, opt, &cand.bounds, br, adj));
    let simd_hdr_off = st.code.len();
    let mut guard_disps = emit_unroll_guard(st.code, ctx.local_stack_bytes, opt, &cand.bounds, adj, bound_reg);
    if let Some(d) = pre_jo { guard_disps.push(d); }
    emit_f32_body_x64(st.code, iv_hw, p0, p1, kind, fma_supported());
    let d_back = emit_jmp_placeholder(st.code);
    st.fixups.push(Fixup::Rel32 { disp_pos: d_back, target_off: simd_hdr_off });
    let merge_off = st.code.len();
    for d in guard_disps { st.fixups.push(Fixup::Rel32 { disp_pos: d, target_off: merge_off }); }
    emit_f32_merge_x64(st.code, ctx.local_stack_bytes, kind);
    if ctx.abi == OsAbi::Windows { emit_win64_restore_xmm(st.code, 2); }
    let scalar_off = st.code.len();
    emit_scalar_tail(f, cand, scalar_off, st, ctx, opt);
    Some(cand.end_idx)
}
