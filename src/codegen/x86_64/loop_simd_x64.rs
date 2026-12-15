// SPDX-License-Identifier: Apache-2.0

use super::encoding::emit_jmp_placeholder;
use super::fast_emit::{emit_alu_reg_imm32, emit_alu_reg_reg, emit_mov_imm_x64, X64FnOpt};
use super::fn_prologue::FnCtxX64;
use super::loop_accum_x64::pick_bound_reg;
use super::loop_unroll_x64::{
    emit_preheader_bound, emit_scalar_tail, emit_unroll_guard, EmitStateX64, UnrollCand,
};
use super::module::OsAbi;
use super::regalloc_x64::lookup_vloc;
use crate::ir::opt::regalloc::VLoc;
use crate::ir::{Inst, IrBinOp, IrFunc, VReg};

fn avx2_supported() -> bool {
    #[cfg(target_arch = "x86_64")]
    {
        std::arch::is_x86_feature_detected!("avx2")
    }
    #[cfg(not(target_arch = "x86_64"))]
    {
        false
    }
}

fn match_simd_add_iv(body: &[Inst], iv: VReg, limit: VReg) -> Option<(u8, u8)> {
    let Inst::BinOp { op: IrBinOp::Add, dst, lhs, rhs } = *body.first()? else { return None; };
    let acc = match body.len() {
        1 => dst,
        2 => match body[1] {
            Inst::Mov { dst: md, src: ms } if ms == dst => md,
            _ => return None,
        },
        _ => return None,
    };
    if acc == iv || acc == limit || !((lhs == acc && rhs == iv) || (rhs == acc && lhs == iv)) {
        return None;
    }
    let (Some(VLoc::Reg(iv_hw)), Some(VLoc::Reg(acc_hw))) = (lookup_vloc(iv), lookup_vloc(acc))
    else {
        return None;
    };
    Some((iv_hw, acc_hw))
}

fn emit_vpxor_ymm_zero(code: &mut Vec<u8>, d: u8) {
    let v = (!d & 0x0f) << 3;
    code.extend_from_slice(&[0xc5, 0x85 | v, 0xef, 0xc0 | ((d & 7) << 3) | (d & 7)]);
}

fn emit_vpaddq_ymm(code: &mut Vec<u8>, dst: u8, s1: u8, s2: u8) {
    let b1 = (u8::from(dst < 8) << 7) | 0x40 | (u8::from(s2 < 8) << 5) | 0x01;
    let b2 = ((!s1 & 0x0f) << 3) | 0x05;
    let modrm = 0xc0 | ((dst & 7) << 3) | (s2 & 7);
    code.extend_from_slice(&[0xc4, b1, b2, 0xd4, modrm]);
}

fn emit_vmovq_to_xmm(code: &mut Vec<u8>, xmm: u8, gpr: u8) {
    let b1 = (u8::from(xmm < 8) << 7) | 0x40 | (u8::from(gpr < 8) << 5) | 0x01;
    let modrm = 0xc0 | ((xmm & 7) << 3) | (gpr & 7);
    code.extend_from_slice(&[0xc4, b1, 0xf9, 0x6e, modrm]);
}

fn emit_vmovq_to_gpr(code: &mut Vec<u8>, gpr: u8, xmm: u8) {
    let b1 = (u8::from(xmm < 8) << 7) | 0x40 | (u8::from(gpr < 8) << 5) | 0x01;
    let modrm = 0xc0 | ((xmm & 7) << 3) | (gpr & 7);
    code.extend_from_slice(&[0xc4, b1, 0xf9, 0x7e, modrm]);
}

fn emit_vpbroadcastq_ymm(code: &mut Vec<u8>, dst: u8, src_xmm: u8) {
    let b1 = (u8::from(dst < 8) << 7) | 0x40 | (u8::from(src_xmm < 8) << 5) | 0x02;
    let modrm = 0xc0 | ((dst & 7) << 3) | (src_xmm & 7);
    code.extend_from_slice(&[0xc4, b1, 0x7d, 0x59, modrm]);
}

fn emit_simd_preheader(code: &mut Vec<u8>, iv_hw: u8) {
    for d in 0..4u8 {
        emit_vpxor_ymm_zero(code, d);
    }
    code.extend_from_slice(&[0x6a, 0x03, 0x6a, 0x02, 0x6a, 0x01, 0x6a, 0x00]);
    code.extend_from_slice(&[0xc5, 0xfe, 0x6f, 0x24, 0x24]);
    code.extend_from_slice(&[0x48, 0x83, 0xc4, 0x20]);
    emit_vmovq_to_xmm(code, 9, iv_hw);
    emit_vpbroadcastq_ymm(code, 9, 9);
    emit_vpaddq_ymm(code, 4, 9, 4);
    emit_mov_imm_x64(code, 0, 4);
    emit_vmovq_to_xmm(code, 9, 0);
    emit_vpbroadcastq_ymm(code, 9, 9);
    for k in 5..8u8 {
        emit_vpaddq_ymm(code, k, k - 1, 9);
    }
    emit_mov_imm_x64(code, 0, 16);
    emit_vmovq_to_xmm(code, 8, 0);
    emit_vpbroadcastq_ymm(code, 8, 8);
}

fn emit_simd_loop_body(code: &mut Vec<u8>, iv_hw: u8) {
    for k in 0..4u8 {
        emit_vpaddq_ymm(code, k, k, k + 4);
    }
    for k in 4..8u8 {
        emit_vpaddq_ymm(code, k, k, 8);
    }
    emit_alu_reg_imm32(code, 0, iv_hw, 16);
}

fn emit_simd_merge(code: &mut Vec<u8>, acc_hw: u8) {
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

pub(super) fn try_emit_simd_reduce_x64(
    f: &IrFunc, cand: &UnrollCand, st: &mut EmitStateX64<'_>, ctx: &FnCtxX64, opt: &X64FnOpt,
) -> Option<usize> {
    if ctx.abi == OsAbi::Windows || !avx2_supported() {
        return None;
    }
    let body_slice = &f.insts[cand.body_start..cand.iv_step_start];
    let (iv_hw, acc_hw) = match_simd_add_iv(body_slice, cand.bounds.iv, cand.bounds.limit)?;
    let bound_reg = pick_bound_reg(body_slice, None, ctx.abi == OsAbi::Windows);
    st.label_offsets[cand.hdr_lbl.0 as usize] = st.code.len();
    emit_simd_preheader(st.code, iv_hw);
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
    emit_simd_loop_body(st.code, iv_hw);
    let d_back = emit_jmp_placeholder(st.code);
    st.fixups.push(super::blob::Fixup::Rel32 { disp_pos: d_back, target_off: simd_hdr_off });
    let merge_off = st.code.len();
    for d in guard_disps {
        st.fixups.push(super::blob::Fixup::Rel32 { disp_pos: d, target_off: merge_off });
    }
    emit_simd_merge(st.code, acc_hw);
    let scalar_off = st.code.len();
    emit_scalar_tail(f, cand, scalar_off, st, ctx, opt);
    Some(cand.end_idx)
}
