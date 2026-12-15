// SPDX-License-Identifier: Apache-2.0

use super::blob::Fixup;
use super::encoding::{emit_jmp_placeholder, emit_jump_or_branch};
use super::fast_emit::{emit_alu_reg_imm32, emit_fused_cmp_branch, X64FnOpt};
use super::fn_prologue::FnCtxX64;
use super::loop_accum_x64::pick_bound_reg;
use super::loop_simd_expr_x64::emit_vmovdqu_sib;
use super::loop_simd_fp_x64::emit_vmovupd_load_sib;
use super::loop_simd_x64::{
    avx2_supported, emit_vmovq_to_gpr, emit_vmovq_to_xmm, emit_vpbroadcastq_ymm,
    emit_win64_restore_xmm, emit_win64_save_xmm, resolve_ptr_x64,
};
use super::loop_unroll_x64::{
    emit_preheader_bound, emit_scalar_tail, emit_straight_inst_x64, emit_unroll_guard,
    EmitStateX64, UnrollCand,
};
use super::module::OsAbi;
use super::regalloc_x64::{emit_load_vreg_x64, emit_store_vreg_x64, lookup_vloc};
use crate::codegen::minmax_match::{match_minmax_loop, MinMaxKind, MinMaxMatch, MinMaxOp};
use crate::ir::opt::regalloc::VLoc;
use crate::ir::{Inst, IrFunc};

fn emit_vbroadcastsd_ymm(code: &mut Vec<u8>, dst: u8, src_xmm: u8) {
    let b1 = (u8::from(dst < 8) << 7) | 0x40 | (u8::from(src_xmm < 8) << 5) | 0x02;
    let modrm = 0xc0 | ((dst & 7) << 3) | (src_xmm & 7);
    code.extend_from_slice(&[0xc4, b1, 0x7d, 0x19, modrm]);
}

fn emit_vminmaxpd_ymm(code: &mut Vec<u8>, op: MinMaxOp, dst: u8, s1: u8, s2: u8) {
    let b1 = (u8::from(dst < 8) << 7) | 0x40 | (u8::from(s2 < 8) << 5) | 0x01;
    let b2 = ((!s1 & 0x0f) << 3) | 0x05;
    let opc = if op == MinMaxOp::Min { 0x5d } else { 0x5f };
    code.extend_from_slice(&[0xc4, b1, b2, opc, 0xc0 | ((dst & 7) << 3) | (s2 & 7)]);
}

fn emit_vpcmpgtq(code: &mut Vec<u8>, ymm: bool, dst: u8, s1: u8, s2: u8) {
    let b1 = (u8::from(dst < 8) << 7) | 0x40 | (u8::from(s2 < 8) << 5) | 0x02;
    let b2 = ((!s1 & 0x0f) << 3) | if ymm { 0x05 } else { 0x01 };
    code.extend_from_slice(&[0xc4, b1, b2, 0x37, 0xc0 | ((dst & 7) << 3) | (s2 & 7)]);
}

fn emit_vpblendvb(code: &mut Vec<u8>, ymm: bool, dst: u8, s1: u8, s2: u8, mask: u8) {
    let b1 = (u8::from(dst < 8) << 7) | 0x40 | (u8::from(s2 < 8) << 5) | 0x03;
    let b2 = ((!s1 & 0x0f) << 3) | if ymm { 0x05 } else { 0x01 };
    code.extend_from_slice(&[0xc4, b1, b2, 0x4c, 0xc0 | ((dst & 7) << 3) | (s2 & 7), mask << 4]);
}

fn emit_i64_minmax_step(code: &mut Vec<u8>, ymm: bool, op: MinMaxOp, acc_v: u8, elem_v: u8, mask: u8) {
    let (lhs, rhs) = if op == MinMaxOp::Min { (acc_v, elem_v) } else { (elem_v, acc_v) };
    emit_vpcmpgtq(code, ymm, mask, lhs, rhs);
    emit_vpblendvb(code, ymm, acc_v, acc_v, elem_v, mask);
}

fn emit_minmax_preheader_x64(code: &mut Vec<u8>, stack: u32, m: MinMaxMatch) -> u8 {
    emit_load_vreg_x64(code, stack, 0, m.acc);
    emit_vmovq_to_xmm(code, 0, 0);
    for d in (0..4u8).rev() {
        match m.kind {
            MinMaxKind::F64 => emit_vbroadcastsd_ymm(code, d, 0),
            MinMaxKind::I64 => emit_vpbroadcastq_ymm(code, d, 0),
        }
    }
    resolve_ptr_x64(code, stack, m.ptr, 2)
}

fn emit_minmax_body_x64(code: &mut Vec<u8>, iv_hw: u8, ptr_base: u8, m: MinMaxMatch) {
    for k in 0..4u8 {
        match m.kind {
            MinMaxKind::F64 => emit_vmovupd_load_sib(code, k + 4, ptr_base, iv_hw, (k as i8) * 32),
            MinMaxKind::I64 => emit_vmovdqu_sib(code, k + 4, ptr_base, iv_hw, k * 32),
        }
    }
    for k in 0..4u8 {
        match m.kind {
            MinMaxKind::F64 => emit_vminmaxpd_ymm(code, m.op, k, k + 4, k),
            MinMaxKind::I64 => emit_i64_minmax_step(code, true, m.op, k, k + 4, 8 + (k & 1)),
        }
    }
    emit_alu_reg_imm32(code, 0, iv_hw, 16);
}

fn emit_minmax_merge_x64(code: &mut Vec<u8>, stack: u32, m: MinMaxMatch) {
    match m.kind {
        MinMaxKind::F64 => {
            let opc = if m.op == MinMaxOp::Min { 0x5d } else { 0x5f };
            emit_vminmaxpd_ymm(code, m.op, 0, 1, 0);
            emit_vminmaxpd_ymm(code, m.op, 2, 3, 2);
            emit_vminmaxpd_ymm(code, m.op, 0, 2, 0);
            code.extend_from_slice(&[0xc4, 0xe3, 0x7d, 0x19, 0xc1, 0x01]);
            code.extend_from_slice(&[0xc5, 0xf1, opc, 0xc0]);
            code.extend_from_slice(&[0xc4, 0xe3, 0x79, 0x05, 0xc8, 0x01]);
            code.extend_from_slice(&[0xc5, 0xf3, opc, 0xc0]);
        }
        MinMaxKind::I64 => {
            emit_i64_minmax_step(code, true, m.op, 0, 1, 8);
            emit_i64_minmax_step(code, true, m.op, 2, 3, 9);
            emit_i64_minmax_step(code, true, m.op, 0, 2, 8);
            code.extend_from_slice(&[0xc4, 0xe3, 0x7d, 0x39, 0xc1, 0x01]);
            emit_i64_minmax_step(code, false, m.op, 0, 1, 8);
            code.extend_from_slice(&[0xc5, 0xf9, 0x70, 0xc8, 0xee]);
            emit_i64_minmax_step(code, false, m.op, 0, 1, 8);
        }
    }
    emit_vmovq_to_gpr(code, 0, 0);
    emit_store_vreg_x64(code, stack, m.acc, 0);
    code.extend_from_slice(&[0xc5, 0xf8, 0x77]);
}

pub(super) fn emit_scalar_body_x64(
    f: &IrFunc, cand: &UnrollCand, st: &mut EmitStateX64<'_>, ctx: &FnCtxX64, opt: &X64FnOpt,
) {
    let mut k = cand.body_start;
    while k <= cand.iv_step_end {
        if opt.fused_cmps.contains(&k) {
            if let (Inst::BinOp { op, lhs, rhs, .. }, Inst::Branch { then_lbl, else_lbl, .. }) =
                (&f.insts[k], &f.insts[k + 1])
            {
                let elide = matches!(f.insts.get(k + 2), Some(Inst::Label(l)) if l == else_lbl);
                emit_fused_cmp_branch(st.code, ctx.local_stack_bytes, opt, (*op, *lhs, *rhs), (*then_lbl, *else_lbl, elide), st.pending_lbls);
                k += 2;
                continue;
            }
        }
        let inst = &f.insts[k];
        if let Inst::Jump(lbl) = inst {
            if k < cand.iv_step_end && matches!(f.insts.get(k + 1), Some(Inst::Label(l)) if l == lbl) {
                k += 1;
                continue;
            }
        }
        if !emit_straight_inst_x64(inst, st.code, st.fixups, ctx, opt) {
            if let Inst::Label(l) = inst { st.label_offsets[l.0 as usize] = st.code.len(); }
            else { emit_jump_or_branch(inst, st.code, ctx.local_stack_bytes, st.pending_lbls); }
        }
        k += 1;
    }
}

pub(super) fn try_emit_simd_minmax_x64(
    f: &IrFunc, cand: &UnrollCand, st: &mut EmitStateX64<'_>, ctx: &FnCtxX64, opt: &X64FnOpt,
) -> Option<usize> {
    if !avx2_supported() { return None; }
    let hdr_idx = if cand.body_lbl.is_some() { cand.body_start - 4 } else { cand.body_start - 1 };
    let m = match_minmax_loop(f, hdr_idx, cand.body_start, cand.iv_step_start, cand.bounds.iv, cand.bounds.limit)?;
    let Some(VLoc::Reg(iv_hw)) = lookup_vloc(cand.bounds.iv) else { return None; };
    if iv_hw == 4 { return None; }
    let body_slice = &f.insts[cand.body_start..cand.iv_step_start];
    let bound_reg = pick_bound_reg(body_slice, None, ctx.abi == OsAbi::Windows);
    st.label_offsets[cand.hdr_lbl.0 as usize] = st.code.len();
    if ctx.abi == OsAbi::Windows { emit_win64_save_xmm(st.code, 4); }
    let ptr_base = emit_minmax_preheader_x64(st.code, ctx.local_stack_bytes, m);
    let adj = if cand.body_lbl.is_some() { 15 } else { 16 };
    let pre_jo = bound_reg.and_then(|br| emit_preheader_bound(st.code, ctx.local_stack_bytes, opt, &cand.bounds, br, adj));
    let simd_hdr_off = st.code.len();
    let mut guard_disps = emit_unroll_guard(st.code, ctx.local_stack_bytes, opt, &cand.bounds, adj, bound_reg);
    if let Some(d) = pre_jo { guard_disps.push(d); }
    emit_minmax_body_x64(st.code, iv_hw, ptr_base, m);
    let d_back = emit_jmp_placeholder(st.code);
    st.fixups.push(Fixup::Rel32 { disp_pos: d_back, target_off: simd_hdr_off });
    let merge_off = st.code.len();
    for d in guard_disps { st.fixups.push(Fixup::Rel32 { disp_pos: d, target_off: merge_off }); }
    emit_minmax_merge_x64(st.code, ctx.local_stack_bytes, m);
    if ctx.abi == OsAbi::Windows { emit_win64_restore_xmm(st.code, 4); }
    let scalar_off = st.code.len();
    emit_scalar_tail(f, cand, scalar_off, st, ctx, opt);
    Some(cand.end_idx)
}
