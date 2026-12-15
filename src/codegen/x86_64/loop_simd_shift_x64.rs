// SPDX-License-Identifier: Apache-2.0

use super::fast_emit::emit_mov_imm_x64;
use super::loop_simd_fp_x64::emit_vex_256_0f;
use super::loop_simd_x64::{emit_vmovq_to_xmm, emit_vpbroadcastq_ymm, emit_vpxor_ymm_zero};
use crate::codegen::simd_map_match::{MapOperand, SimdMapKind, SimdMapMatch, SimdMapOp};
use crate::codegen::simd_select_match::{CmpOp, SimdSelectMatch};

pub(super) fn i32_minmax_opc(m: &SimdSelectMatch) -> Option<u8> {
    if m.cmp_kind != SimdMapKind::I32 || m.val_kind != SimdMapKind::I32 { return None; }
    let (tf, ft) = (m.true_val == m.cmp_lhs && m.false_val == m.cmp_rhs, m.true_val == m.cmp_rhs && m.false_val == m.cmp_lhs);
    match (m.cmp_op, tf, ft) {
        (CmpOp::Lt | CmpOp::Le, true, _) | (CmpOp::Gt | CmpOp::Ge, _, true) => Some(0x39),
        (CmpOp::Gt | CmpOp::Ge, true, _) | (CmpOp::Lt | CmpOp::Le, _, true) => Some(0x3d),
        _ => None,
    }
}

fn emit_vex_256_0f38_w(code: &mut Vec<u8>, w1: bool, op: u8, dst: u8, s1: u8, s2: u8) {
    let b1 = (u8::from(dst < 8) << 7) | 0x40 | (u8::from(s2 < 8) << 5) | 0x02;
    let b2 = (u8::from(w1) << 7) | ((!s1 & 0x0f) << 3) | 0x05;
    let modrm = 0xc0 | ((dst & 7) << 3) | (s2 & 7);
    code.extend_from_slice(&[0xc4, b1, b2, op, modrm]);
}

pub(super) fn emit_i32_mul_ymm(code: &mut Vec<u8>, dst: u8, s1: u8, s2: u8) {
    emit_vex_256_0f38_w(code, false, 0x40, dst, s1, s2);
}

pub(super) fn emit_shift_preheader_x64(code: &mut Vec<u8>, m: SimdMapMatch) {
    if !matches!(m.kind, SimdMapKind::I64 | SimdMapKind::I32) || !matches!(m.op, SimdMapOp::Shl | SimdMapOp::Shr) {
        return;
    }
    if m.kind == SimdMapKind::I64 && m.op == SimdMapOp::Shr {
        emit_vpxor_ymm_zero(code, 8);
    }
    if matches!(m.rhs, MapOperand::Array(_)) {
        emit_mov_imm_x64(code, 0, 63);
        emit_vmovq_to_xmm(code, 9, 0);
        if m.kind == SimdMapKind::I32 {
            code.extend_from_slice(&[0xc4, 0x42, 0x7d, 0x58, 0xc9]);
        } else {
            emit_vpbroadcastq_ymm(code, 9, 9);
        }
    }
}

pub(super) fn emit_shift_step_x64(code: &mut Vec<u8>, m: SimdMapMatch, k: u8, s1: u8, s2: u8) {
    let has_rhs = matches!(m.rhs, MapOperand::Array(_));
    let cnt = if has_rhs {
        emit_vex_256_0f(code, true, 0xdb, 10, s2, 9);
        10
    } else {
        s2
    };
    if m.op == SimdMapOp::Shl {
        emit_vex_256_0f38_w(code, m.kind == SimdMapKind::I64, 0x47, k, s1, cnt);
        return;
    }
    if m.kind == SimdMapKind::I32 {
        emit_vex_256_0f38_w(code, false, 0x46, k, s1, cnt);
        return;
    }
    emit_vex_256_0f38_w(code, false, 0x37, 11, 8, s1);
    emit_vex_256_0f(code, true, 0xef, k, s1, 11);
    emit_vex_256_0f38_w(code, true, 0x45, k, k, cnt);
    emit_vex_256_0f(code, true, 0xef, k, k, 11);
}
