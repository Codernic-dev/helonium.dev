// SPDX-License-Identifier: Apache-2.0

use super::encoding::emit_jmp_placeholder;
use super::fast_emit::{emit_alu_reg_imm32, X64FnOpt};
use super::fn_prologue::FnCtxX64;
use super::loop_accum_x64::pick_bound_reg;
use super::loop_simd_fp_x64::{
    emit_f64_simd_merge, emit_vaddpd_ymm, emit_vmovupd_load_sib, emit_vxorpd_ymm_zero,
};
use super::loop_simd_x64::fma_supported;
use super::loop_unroll_x64::{
    emit_preheader_bound, emit_scalar_tail, emit_unroll_guard, EmitStateX64, UnrollCand,
};
use super::module::OsAbi;
use super::regalloc_x64::{emit_load_vreg_x64, lookup_vloc};
use crate::ir::opt::regalloc::VLoc;
use crate::ir::{Inst, IrFloatOp, IrFunc, ScalarKind, VReg};

pub(crate) fn match_f64_dot_ir(
    body: &[Inst], iv: VReg, limit: VReg,
) -> Option<(VReg, VReg, VReg)> {
    let Inst::LoadElem { dst: ea, ptr: pa, idx: ia, kind: ScalarKind::F64 } = *body.first()? else {
        return None;
    };
    let Inst::LoadElem { dst: eb, ptr: pb, idx: ib, kind: ScalarKind::F64 } = *body.get(1)? else {
        return None;
    };
    if ia != iv || ib != iv || ea == eb || [ea, eb, pa, pb].contains(&iv)
        || [ea, eb, pa, pb].contains(&limit) || [ea, eb].contains(&pa) || [ea, eb].contains(&pb)
    {
        return None;
    }
    let &Inst::FloatBinOp { op: IrFloatOp::Mul, dst: prod, lhs: ml, rhs: mr } = body.get(2)? else {
        return None;
    };
    if !((ml == ea && mr == eb) || (ml == eb && mr == ea))
        || [iv, limit, pa, pb].contains(&prod)
    {
        return None;
    }
    let &Inst::FloatBinOp { op: IrFloatOp::Add, dst: ad, lhs: al, rhs: ar } = body.get(3)? else {
        return None;
    };
    let acc = match body.len() {
        4 => ad,
        5 => match body[4] {
            Inst::Mov { dst: md, src: ms } if ms == ad => md,
            _ => return None,
        },
        _ => return None,
    };
    if [iv, limit, pa, pb, ea, eb, prod].contains(&acc)
        || !((al == acc && ar == prod) || (ar == acc && al == prod))
    {
        return None;
    }
    Some((acc, pa, pb))
}

fn match_f64_dot_x64(body: &[Inst], iv: VReg, limit: VReg) -> Option<(u8, u8, VReg, VReg)> {
    let (acc, pa, pb) = match_f64_dot_ir(body, iv, limit)?;
    let (Some(VLoc::Reg(iv_hw)), Some(VLoc::Reg(acc_hw))) = (lookup_vloc(iv), lookup_vloc(acc))
    else {
        return None;
    };
    if iv_hw == 4 {
        return None;
    }
    Some((iv_hw, acc_hw, pa, pb))
}

fn resolve_ptr_x64(code: &mut Vec<u8>, stack: u32, ptr: VReg, scratch: u8) -> u8 {
    match lookup_vloc(ptr) {
        Some(VLoc::Reg(hw)) if hw != 4 => hw,
        _ => {
            emit_load_vreg_x64(code, stack, scratch, ptr);
            scratch
        }
    }
}

fn emit_vex_256_pd(code: &mut Vec<u8>, enc: (u8, u8, u8), dst: u8, s1: u8, s2: u8) {
    let (map, w_bit, op) = enc;
    let b1 = (u8::from(dst < 8) << 7) | 0x40 | (u8::from(s2 < 8) << 5) | map;
    let b2 = w_bit | ((!s1 & 0x0f) << 3) | 0x05;
    let modrm = 0xc0 | ((dst & 7) << 3) | (s2 & 7);
    code.extend_from_slice(&[0xc4, b1, b2, op, modrm]);
}

fn emit_f64_dot_body(code: &mut Vec<u8>, iv_hw: u8, pa: u8, pb: u8, use_fma: bool) {
    for k in 0..4u8 {
        emit_vmovupd_load_sib(code, 4, pa, iv_hw, (k as i8) * 32);
        emit_vmovupd_load_sib(code, 5, pb, iv_hw, (k as i8) * 32);
        if use_fma {
            emit_vex_256_pd(code, (0x02, 0x80, 0xb8), k, 4, 5);
        } else {
            emit_vex_256_pd(code, (0x01, 0x00, 0x59), 4, 4, 5);
            emit_vaddpd_ymm(code, k, k, 4);
        }
    }
    emit_alu_reg_imm32(code, 0, iv_hw, 16);
}

pub(super) fn try_emit_simd_f64_dot_x64(
    f: &IrFunc, cand: &UnrollCand, st: &mut EmitStateX64<'_>, ctx: &FnCtxX64, opt: &X64FnOpt,
) -> Option<usize> {
    if !super::loop_simd_x64::avx2_supported() { return None; }
    let body_slice = &f.insts[cand.body_start..cand.iv_step_start];
    let (iv_hw, acc_hw, pa, pb) = match_f64_dot_x64(body_slice, cand.bounds.iv, cand.bounds.limit)?;
    let bound_reg = pick_bound_reg(body_slice, None, ctx.abi == OsAbi::Windows);
    if bound_reg.is_none() && !matches!(lookup_vloc(pb), Some(VLoc::Reg(r)) if r != 4 && r != 0) {
        return None;
    }
    st.label_offsets[cand.hdr_lbl.0 as usize] = st.code.len();
    for d in 0..4u8 {
        emit_vxorpd_ymm_zero(st.code, d);
    }
    let pa_hw = resolve_ptr_x64(st.code, ctx.local_stack_bytes, pa, 2);
    let pb_hw = resolve_ptr_x64(st.code, ctx.local_stack_bytes, pb, 0);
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
    emit_f64_dot_body(st.code, iv_hw, pa_hw, pb_hw, fma_supported());
    let d_back = emit_jmp_placeholder(st.code);
    st.fixups.push(super::blob::Fixup::Rel32 { disp_pos: d_back, target_off: simd_hdr_off });
    let merge_off = st.code.len();
    for d in guard_disps {
        st.fixups.push(super::blob::Fixup::Rel32 { disp_pos: d, target_off: merge_off });
    }
    emit_f64_simd_merge(st.code, acc_hw);
    let scalar_off = st.code.len();
    emit_scalar_tail(f, cand, scalar_off, st, ctx, opt);
    Some(cand.end_idx)
}
