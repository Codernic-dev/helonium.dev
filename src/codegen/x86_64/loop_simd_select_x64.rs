// SPDX-License-Identifier: Apache-2.0

use std::collections::HashMap;

use super::blob::Fixup;
use super::encoding::emit_jmp_placeholder;
use super::fast_emit::{emit_alu_reg_imm32, emit_mov_imm_x64, X64FnOpt};
use super::fn_prologue::FnCtxX64;
use super::loop_accum_x64::pick_bound_reg;
use super::loop_simd_fp_x64::{emit_vmov_sib_x64, load_ptr_src_x64};
use super::loop_simd_map_x64::{emit_alias_pair_x64, emit_slot_alias_x64, emit_span_bytes_x64};
use super::loop_simd_shift_x64::i32_minmax_opc;
use super::loop_simd_x64::{
    avx2_supported, emit_vmovq_to_xmm, emit_vpbroadcastq_ymm, emit_win64_restore_xmm,
    emit_win64_save_xmm,
};
use super::loop_unroll_x64::{
    emit_preheader_bound, emit_scalar_tail, emit_unroll_guard, EmitStateX64, UnrollCand,
};
use super::module::OsAbi;
use super::regalloc_x64::{emit_load_vreg_x64, free_caller_regs_x64, lookup_vloc};
use crate::codegen::simd_map_match::{PtrSrc, SimdMapKind};
use crate::codegen::simd_select_match::{match_simd_select_loop, CmpOp, SelectOperand, SimdSelectMatch};
use crate::ir::opt::regalloc::VLoc;
use crate::ir::{IrFunc, VReg};

fn emit_vex_3b(code: &mut Vec<u8>, map: u8, pp66: bool, dst: u8, s1: u8, s2: u8, opc: u8) {
    let b1 = (u8::from(dst < 8) << 7) | 0x40 | (u8::from(s2 < 8) << 5) | map;
    let b2 = ((!s1 & 0x0f) << 3) | if pp66 { 0x05 } else { 0x04 };
    code.extend_from_slice(&[0xc4, b1, b2, opc, 0xc0 | ((dst & 7) << 3) | (s2 & 7)]);
}

fn emit_broadcast_x64(code: &mut Vec<u8>, stack: u32, opt: &X64FnOpt, kind: SimdMapKind, dst: u8, op: SelectOperand) {
    match op {
        SelectOperand::Imm(c) => emit_mov_imm_x64(code, 0, c),
        SelectOperand::Scalar(v) => {
            if let Some(&c) = opt.elided_consts.get(&v) { emit_mov_imm_x64(code, 0, c); }
            else { emit_load_vreg_x64(code, stack, 0, v); }
        }
        SelectOperand::Array(_) => return,
    }
    emit_vmovq_to_xmm(code, dst, 0);
    if kind.is_32() {
        let b1 = (u8::from(dst < 8) << 7) | 0x40 | (u8::from(dst < 8) << 5) | 0x02;
        code.extend_from_slice(&[0xc4, b1, 0x7d, if kind == SimdMapKind::I32 { 0x58 } else { 0x18 }, 0xc0 | ((dst & 7) << 3) | (dst & 7)]);
    } else {
        emit_vpbroadcastq_ymm(code, dst, dst);
    }
}

struct SelectPlanX64 {
    pc_hw: u8,
    arrs: Vec<(PtrSrc, u8)>,
    scalars: Vec<(SelectOperand, u8)>,
    op_ymms: [u8; 4],
}

fn plan_select_regs(m: &SimdSelectMatch, iv_hw: u8, br: u8, win64: bool) -> Option<SelectPlanX64> {
    let pc_hw = match m.dst_ptr {
        PtrSrc::Direct(v) => match lookup_vloc(v) {
            Some(VLoc::Reg(hw)) if hw != 4 && hw != iv_hw && hw != br => hw,
            _ => 2,
        },
        PtrSrc::Load64 { .. } => 2,
    };
    let mut pool: Vec<u8> = vec![0, 1, 9];
    for r in free_caller_regs_x64(win64) {
        if r != br && r != 9 && r != iv_hw && r != pc_hw && !pool.contains(&r) { pool.push(r); }
    }
    let (mut arrs, mut scalars, mut op_ymms, mut pi, mut sy) = (Vec::new(), Vec::new(), [0u8; 4], 0usize, 6u8);
    for (slot, op) in [m.cmp_lhs, m.cmp_rhs, m.true_val, m.false_val].into_iter().enumerate() {
        op_ymms[slot] = match op {
            SelectOperand::Array(ps) => {
                if let Some(i) = arrs.iter().position(|&(p, _)| p == ps) { i as u8 } else {
                    let hw = if ps == m.dst_ptr { pc_hw } else if let PtrSrc::Direct(v) = ps {
                        match lookup_vloc(v) {
                            Some(VLoc::Reg(r)) if r != 4 && r != iv_hw && r != br && r != pc_hw => r,
                            _ => { let r = *pool.get(pi)?; pi += 1; r }
                        }
                    } else { let r = *pool.get(pi)?; pi += 1; r };
                    arrs.push((ps, hw));
                    (arrs.len() - 1) as u8
                }
            }
            _ => {
                if let Some(&(_, ymm)) = scalars.iter().find(|&&(s, _)| s == op) { ymm } else {
                    let ymm = sy;
                    scalars.push((op, ymm));
                    sy += 1;
                    ymm
                }
            }
        };
    }
    Some(SelectPlanX64 { pc_hw, arrs, scalars, op_ymms })
}

fn emit_cmp_and_blend_x64(code: &mut Vec<u8>, m: &SimdSelectMatch, plan: &SelectPlanX64) {
    let [lr, rr, tr, fr] = plan.op_ymms;
    if let Some(mm) = i32_minmax_opc(m) { emit_vex_3b(code, 0x02, true, 5, lr, rr, mm); return; }
    let swap = if matches!(m.cmp_kind, SimdMapKind::I64 | SimdMapKind::I32) {
        let (map, eq_op, gt_op) = if m.cmp_kind == SimdMapKind::I32 { (0x01, 0x76, 0x66) } else { (0x02, 0x29, 0x37) };
        let (opc, s1, s2, sw) = match m.cmp_op {
            CmpOp::Eq => (eq_op, lr, rr, false), CmpOp::Ne => (eq_op, lr, rr, true),
            CmpOp::Gt => (gt_op, lr, rr, false), CmpOp::Lt => (gt_op, rr, lr, false),
            CmpOp::Le => (gt_op, lr, rr, true), CmpOp::Ge => (gt_op, rr, lr, true),
        };
        emit_vex_3b(code, map, true, 4, s1, s2, opc);
        sw
    } else {
        let imm = match m.cmp_op {
            CmpOp::Eq => 0x00, CmpOp::Ne => 0x04, CmpOp::Lt => 0x11,
            CmpOp::Le => 0x12, CmpOp::Gt => 0x1e, CmpOp::Ge => 0x1d,
        };
        emit_vex_3b(code, 0x01, m.cmp_kind == SimdMapKind::F64, 4, lr, rr, 0xc2);
        code.push(imm);
        false
    };
    let (f_src, t_src) = if swap { (tr, fr) } else { (fr, tr) };
    let opc = match m.val_kind { SimdMapKind::I64 | SimdMapKind::I32 => 0x4c, SimdMapKind::F64 => 0x4b, SimdMapKind::F32 => 0x4a };
    emit_vex_3b(code, 0x03, true, 5, f_src, t_src, opc);
    code.push(4 << 4);
}

fn emit_select_body_x64(code: &mut Vec<u8>, m: &SimdSelectMatch, plan: &SelectPlanX64, iv_hw: u8) {
    let step = if m.val_kind.is_32() { 32 } else { 16 };
    for k in 0..4u8 {
        let disp = (k as i8) * 32;
        for (idx, &(ps, ptr_hw)) in plan.arrs.iter().enumerate() {
            let kind = if m.cmp_lhs == SelectOperand::Array(ps) || m.cmp_rhs == SelectOperand::Array(ps) {
                m.cmp_kind
            } else { m.val_kind };
            emit_vmov_sib_x64(code, kind, false, (idx as u8, iv_hw), ptr_hw, disp);
        }
        emit_cmp_and_blend_x64(code, m, plan);
        emit_vmov_sib_x64(code, m.val_kind, true, (5, iv_hw), plan.pc_hw, disp);
    }
    emit_alu_reg_imm32(code, 0, iv_hw, step);
}

fn check_alias_and_load_ptrs_x64(
    code: &mut Vec<u8>, stack: u32, opt: &X64FnOpt, cand: &UnrollCand,
    m: &SimdSelectMatch, plan: &SelectPlanX64, iv_hw: u8, disps: &mut Vec<usize>,
) {
    let is_32 = m.val_kind.is_32();
    let pc_hw = load_ptr_src_x64(code, stack, m.dst_ptr, plan.pc_hw, false);
    emit_span_bytes_x64(code, stack, opt, &cand.bounds, iv_hw, if is_32 { 4 } else { 8 }, disps);
    for &(ps, _) in &plan.arrs {
        if ps != m.dst_ptr { emit_alias_pair_x64(code, stack, ps, pc_hw, disps); }
    }
    for ps in plan.arrs.iter().map(|&(p, _)| p).chain(std::iter::once(m.dst_ptr)) {
        if let PtrSrc::Load64 { base, offset } = ps {
            emit_slot_alias_x64(code, stack, (base, offset), pc_hw, iv_hw, is_32, disps);
        }
    }
    for &(ps, hw) in &plan.arrs {
        if ps != m.dst_ptr { load_ptr_src_x64(code, stack, ps, hw, false); }
    }
}

pub(super) fn try_emit_simd_select_x64(
    f: &IrFunc, cand: &UnrollCand, _consts: &HashMap<VReg, i64>,
    st: &mut EmitStateX64<'_>, ctx: &FnCtxX64, opt: &X64FnOpt,
) -> Option<usize> {
    if !avx2_supported() { return None; }
    let m = match_simd_select_loop(f, cand.body_start, cand.iv_step_start, cand.bounds.iv, cand.bounds.limit)?;
    let Some(VLoc::Reg(iv_hw)) = lookup_vloc(cand.bounds.iv) else { return None; };
    if iv_hw == 4 { return None; }
    let win64 = ctx.abi == OsAbi::Windows;
    let br = pick_bound_reg(&f.insts[cand.body_start..cand.iv_step_start], None, win64).filter(|&r| r != 9)?;
    let plan = plan_select_regs(&m, iv_hw, br, win64)?;
    let xmm_cnt = plan.scalars.len() as u8;
    st.label_offsets[cand.hdr_lbl.0 as usize] = st.code.len();
    if win64 && xmm_cnt > 0 { emit_win64_save_xmm(st.code, xmm_cnt); }
    let step = if m.val_kind.is_32() { 32 } else { 16 };
    let adj = if cand.body_lbl.is_some() { step - 1 } else { step };
    let mut guard_disps = Vec::new();
    if let Some(d) = emit_preheader_bound(st.code, ctx.local_stack_bytes, opt, &cand.bounds, br, adj) { guard_disps.push(d); }
    guard_disps.extend(emit_unroll_guard(st.code, ctx.local_stack_bytes, opt, &cand.bounds, adj, Some(br)));
    for &(op, ymm) in &plan.scalars { emit_broadcast_x64(st.code, ctx.local_stack_bytes, opt, m.val_kind, ymm, op); }
    check_alias_and_load_ptrs_x64(st.code, ctx.local_stack_bytes, opt, cand, &m, &plan, iv_hw, &mut guard_disps);
    let simd_hdr_off = st.code.len();
    guard_disps.extend(emit_unroll_guard(st.code, ctx.local_stack_bytes, opt, &cand.bounds, adj, Some(br)));
    emit_select_body_x64(st.code, &m, &plan, iv_hw);
    let d_back = emit_jmp_placeholder(st.code);
    st.fixups.push(Fixup::Rel32 { disp_pos: d_back, target_off: simd_hdr_off });
    let merge_off = st.code.len();
    for d in guard_disps { st.fixups.push(Fixup::Rel32 { disp_pos: d, target_off: merge_off }); }
    st.code.extend_from_slice(&[0xc5, 0xf8, 0x77]);
    if win64 && xmm_cnt > 0 { emit_win64_restore_xmm(st.code, xmm_cnt); }
    emit_scalar_tail(f, cand, st.code.len(), st, ctx, opt);
    Some(cand.end_idx)
}
