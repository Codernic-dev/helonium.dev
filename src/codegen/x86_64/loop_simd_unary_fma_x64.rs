// SPDX-License-Identifier: Apache-2.0

use super::blob::Fixup;
use super::encoding::emit_jmp_placeholder;
use super::fast_emit::{emit_alu_reg_imm32, emit_mov_imm_x64, X64FnOpt};
use super::fn_prologue::FnCtxX64;
use super::loop_accum_x64::pick_bound_reg;
use super::loop_simd_fp_x64::{emit_vmov_sib_x64, load_ptr_src_x64};
use super::loop_simd_map_x64::{emit_alias_pair_x64, emit_slot_alias_x64, emit_span_bytes_x64};
use super::loop_simd_x64::{avx2_supported, emit_vmovq_to_xmm, emit_vpbroadcastq_ymm, fma_supported};
use super::loop_unroll_x64::{
    emit_preheader_bound, emit_scalar_tail, emit_unroll_guard, EmitStateX64, UnrollCand,
};
use super::module::OsAbi;
use super::regalloc_x64::{emit_load_vreg_x64, lookup_vloc};
use crate::codegen::simd_map_match::{PtrSrc, SimdMapKind};
use crate::codegen::simd_unary_fma_match::{
    match_simd_unary_fma_loop, FmaOperand, SimdUnaryFmaMatch, SimdUnaryOp,
};
use crate::ir::opt::regalloc::VLoc;
use crate::ir::IrFunc;

fn emit_vex_3b(code: &mut Vec<u8>, map: u8, pp66: bool, w1: bool, dst: u8, s1: u8, s2: u8, opc: u8) {
    let b1 = (u8::from(dst < 8) << 7) | 0x40 | (u8::from(s2 < 8) << 5) | map;
    let b2 = (u8::from(w1) << 7) | ((!s1 & 0x0f) << 3) | 0x04 | u8::from(pp66);
    code.extend_from_slice(&[0xc4, b1, b2, opc, 0xc0 | ((dst & 7) << 3) | (s2 & 7)]);
}

fn emit_broadcast_val_x64(code: &mut Vec<u8>, stack: u32, opt: &X64FnOpt, kind: SimdMapKind, ymm: u8, op: FmaOperand) {
    match op {
        FmaOperand::Imm(c) => emit_mov_imm_x64(code, 0, c),
        FmaOperand::Scalar(v) => {
            if let Some(&c) = opt.elided_consts.get(&v) { emit_mov_imm_x64(code, 0, c); }
            else { emit_load_vreg_x64(code, stack, 0, v); }
        }
        FmaOperand::Array(_) => return,
    }
    emit_vmovq_to_xmm(code, ymm, 0);
    if kind == SimdMapKind::F32 {
        code.extend_from_slice(&[0xc4, 0xe2, 0x7d, 0x18, 0xc0 | ((ymm & 7) << 3) | (ymm & 7)]);
    } else {
        emit_vpbroadcastq_ymm(code, ymm, ymm);
    }
}

struct PtrPlanX64 { pc_hw: u8, arrs: Vec<(PtrSrc, u8)>, scalars: Vec<(FmaOperand, u8)>, op_ymms: [u8; 3] }

fn plan_ptrs_x64(m: SimdUnaryFmaMatch, iv_hw: u8, br: u8) -> PtrPlanX64 {
    let dst_ptr = match m { SimdUnaryFmaMatch::Unary { dst_ptr, .. } | SimdUnaryFmaMatch::Fma { dst_ptr, .. } => dst_ptr };
    let pc_hw = match dst_ptr {
        PtrSrc::Direct(v) => match lookup_vloc(v) {
            Some(VLoc::Reg(r)) if ![4, 5, 0, 1, 9, iv_hw, br].contains(&r) => r,
            _ => 2,
        },
        PtrSrc::Load64 { .. } => 2,
    };
    let (mut arrs, mut scalars, mut op_ymms, mut sy) = (Vec::new(), Vec::new(), [0u8; 3], 4u8);
    let ops = match m {
        SimdUnaryFmaMatch::Unary { src, .. } => [Some(FmaOperand::Array(src)), None, None],
        SimdUnaryFmaMatch::Fma { mul_lhs, mul_rhs, add_op, .. } => [Some(mul_lhs), Some(mul_rhs), Some(add_op)],
    };
    for (slot, op) in ops.into_iter().enumerate().filter_map(|(i, o)| o.map(|v| (i, v))) {
        op_ymms[slot] = match op {
            FmaOperand::Array(ps) => arrs.iter().position(|&(p, _)| p == ps).unwrap_or_else(|| {
                arrs.push((ps, u8::MAX)); arrs.len() - 1
            }) as u8,
            _ => if let Some(&(_, y)) = scalars.iter().find(|&&(s, _)| s == op) { y } else {
                let y = sy; scalars.push((op, y)); sy += 1; y
            },
        };
    }
    PtrPlanX64 { pc_hw, arrs, scalars, op_ymms }
}

fn resolve_and_alias_x64(
    code: &mut Vec<u8>, stack: u32, opt: &X64FnOpt, cand: &UnrollCand,
    kind: SimdMapKind, dst_ptr: PtrSrc, plan: &mut PtrPlanX64, iv_hw: u8, br: u8, disps: &mut Vec<usize>,
) {
    let is_f32 = kind == SimdMapKind::F32;
    let pc_hw = load_ptr_src_x64(code, stack, dst_ptr, plan.pc_hw, false);
    emit_span_bytes_x64(code, stack, opt, &cand.bounds, iv_hw, if is_f32 { 4 } else { 8 }, disps);
    for &(ps, _) in &plan.arrs {
        if ps != dst_ptr { emit_alias_pair_x64(code, stack, ps, pc_hw, disps); }
    }
    for ps in plan.arrs.iter().map(|&(p, _)| p).chain(std::iter::once(dst_ptr)) {
        if let PtrSrc::Load64 { base, offset } = ps {
            emit_slot_alias_x64(code, stack, (base, offset), pc_hw, iv_hw, is_f32, disps);
        }
    }
    let mut used = vec![4u8, 5, iv_hw, br, pc_hw];
    for (ps, hw) in &mut plan.arrs {
        if *ps == dst_ptr { *hw = pc_hw; }
        else if let PtrSrc::Direct(v) = *ps {
            if let Some(VLoc::Reg(r)) = lookup_vloc(v) { if !used.contains(&r) { *hw = r; used.push(r); } }
        }
    }
    for (ps, hw) in &mut plan.arrs {
        if *hw == u8::MAX {
            let scratch = [0u8, 1, 9, 10, 11].into_iter().find(|r| !used.contains(r)).unwrap_or(0);
            used.push(scratch);
            *hw = load_ptr_src_x64(code, stack, *ps, scratch, true);
        }
    }
}

fn emit_preheader_broadcasts_x64(code: &mut Vec<u8>, stack: u32, opt: &X64FnOpt, m: SimdUnaryFmaMatch, plan: &PtrPlanX64) {
    match m {
        SimdUnaryFmaMatch::Unary { kind, op, .. } => {
            let mask = match (kind, op) {
                (SimdMapKind::F64, SimdUnaryOp::Abs) => Some(i64::MAX),
                (SimdMapKind::F64, SimdUnaryOp::Neg) => Some(i64::MIN),
                (SimdMapKind::F32, SimdUnaryOp::Abs) => Some(0x7fff_ffff),
                (SimdMapKind::F32, SimdUnaryOp::Neg) => Some(0x8000_0000_u32 as i64),
                _ => None,
            };
            if let Some(imm) = mask { emit_broadcast_val_x64(code, stack, opt, kind, 4, FmaOperand::Imm(imm)); }
        }
        SimdUnaryFmaMatch::Fma { kind, .. } => {
            for &(op, ymm) in &plan.scalars { emit_broadcast_val_x64(code, stack, opt, kind, ymm, op); }
        }
    }
}

fn emit_unary_body_x64(code: &mut Vec<u8>, kind: SimdMapKind, op: SimdUnaryOp, plan: &PtrPlanX64, iv_hw: u8) {
    let (is_f32, pa_hw) = (kind == SimdMapKind::F32, plan.arrs[0].1);
    for k in 0..4u8 { emit_vmov_sib_x64(code, kind, false, (k, iv_hw), pa_hw, (k as i8) * 32); }
    for k in 0..4u8 {
        match op {
            SimdUnaryOp::Sqrt => emit_vex_3b(code, 0x01, !is_f32, false, k, 0, k, 0x51),
            SimdUnaryOp::Abs => emit_vex_3b(code, 0x01, !is_f32, false, k, k, 4, 0x54),
            SimdUnaryOp::Neg => emit_vex_3b(code, 0x01, !is_f32, false, k, k, 4, 0x57),
        }
    }
    for k in 0..4u8 { emit_vmov_sib_x64(code, kind, true, (k, iv_hw), plan.pc_hw, (k as i8) * 32); }
    emit_alu_reg_imm32(code, 0, iv_hw, if is_f32 { 32 } else { 16 });
}

fn emit_fma_body_x64(
    code: &mut Vec<u8>, kind: SimdMapKind, mul_lhs: FmaOperand,
    plan: &PtrPlanX64, iv_hw: u8, use_fma: bool,
) {
    let (is_f32, [yl, yr, ya]) = (kind == SimdMapKind::F32, plan.op_ymms);
    for k in 0..4u8 {
        let disp = (k as i8) * 32;
        for (idx, &(_, ptr_hw)) in plan.arrs.iter().enumerate() {
            emit_vmov_sib_x64(code, kind, false, (idx as u8, iv_hw), ptr_hw, disp);
        }
        let out_y = if use_fma && matches!(mul_lhs, FmaOperand::Array(_)) {
            emit_vex_3b(code, 0x02, true, !is_f32, yl, yr, ya, 0xa8); yl
        } else if use_fma {
            emit_vex_3b(code, 0x02, true, !is_f32, ya, yl, yr, 0xb8); ya
        } else {
            emit_vex_3b(code, 0x01, !is_f32, false, 3, yl, yr, 0x59);
            emit_vex_3b(code, 0x01, !is_f32, false, 3, 3, ya, 0x58); 3
        };
        emit_vmov_sib_x64(code, kind, true, (out_y, iv_hw), plan.pc_hw, disp);
    }
    emit_alu_reg_imm32(code, 0, iv_hw, if is_f32 { 32 } else { 16 });
}

pub(super) fn try_emit_simd_unary_fma_x64(
    f: &IrFunc, cand: &UnrollCand, st: &mut EmitStateX64<'_>, ctx: &FnCtxX64, opt: &X64FnOpt,
) -> Option<usize> {
    if !avx2_supported() { return None; }
    let m = match_simd_unary_fma_loop(f, cand.body_start, cand.iv_step_start, cand.bounds.iv, cand.bounds.limit)?;
    let Some(VLoc::Reg(iv_hw)) = lookup_vloc(cand.bounds.iv) else { return None; };
    if iv_hw == 4 || iv_hw == 9 { return None; }
    let br = pick_bound_reg(&f.insts[cand.body_start..cand.iv_step_start], None, ctx.abi == OsAbi::Windows).filter(|&r| r != 9)?;
    let (kind, dst_ptr) = match m {
        SimdUnaryFmaMatch::Unary { kind, dst_ptr, .. } | SimdUnaryFmaMatch::Fma { kind, dst_ptr, .. } => (kind, dst_ptr),
    };
    let mut plan = plan_ptrs_x64(m, iv_hw, br);
    st.label_offsets[cand.hdr_lbl.0 as usize] = st.code.len();
    let step = if kind == SimdMapKind::F32 { 32 } else { 16 };
    let adj = if cand.body_lbl.is_some() { step - 1 } else { step };
    let mut guard_disps = Vec::new();
    if let Some(d) = emit_preheader_bound(st.code, ctx.local_stack_bytes, opt, &cand.bounds, br, adj) { guard_disps.push(d); }
    guard_disps.extend(emit_unroll_guard(st.code, ctx.local_stack_bytes, opt, &cand.bounds, adj, Some(br)));
    emit_preheader_broadcasts_x64(st.code, ctx.local_stack_bytes, opt, m, &plan);
    resolve_and_alias_x64(st.code, ctx.local_stack_bytes, opt, cand, kind, dst_ptr, &mut plan, iv_hw, br, &mut guard_disps);
    let simd_hdr_off = st.code.len();
    guard_disps.extend(emit_unroll_guard(st.code, ctx.local_stack_bytes, opt, &cand.bounds, adj, Some(br)));
    match m {
        SimdUnaryFmaMatch::Unary { op, .. } => emit_unary_body_x64(st.code, kind, op, &plan, iv_hw),
        SimdUnaryFmaMatch::Fma { mul_lhs, .. } => emit_fma_body_x64(st.code, kind, mul_lhs, &plan, iv_hw, fma_supported()),
    }
    let d_back = emit_jmp_placeholder(st.code);
    st.fixups.push(Fixup::Rel32 { disp_pos: d_back, target_off: simd_hdr_off });
    let merge_off = st.code.len();
    for d in guard_disps { st.fixups.push(Fixup::Rel32 { disp_pos: d, target_off: merge_off }); }
    st.code.extend_from_slice(&[0xc5, 0xf8, 0x77]);
    emit_scalar_tail(f, cand, st.code.len(), st, ctx, opt);
    Some(cand.end_idx)
}
