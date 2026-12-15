// SPDX-License-Identifier: Apache-2.0

use super::fast_emit::emit_mov_imm_x64;
use super::loop_simd_fp_x64::emit_vex_256_0f;
use super::loop_simd_x64::{emit_vmovq_to_xmm, emit_vpbroadcastq_ymm, emit_vpxor_ymm_zero};
use crate::codegen::simd_map_match::{MapOperand, SimdMapKind, SimdMapMatch, SimdMapOp};

fn emit_vex_256_0f38_w(code: &mut Vec<u8>, w1: bool, op: u8, dst: u8, s1: u8, s2: u8) {
    let b1 = (u8::from(dst < 8) << 7) | 0x40 | (u8::from(s2 < 8) << 5) | 0x02;
    let b2 = (u8::from(w1) << 7) | ((!s1 & 0x0f) << 3) | 0x05;
    let modrm = 0xc0 | ((dst & 7) << 3) | (s2 & 7);
    code.extend_from_slice(&[0xc4, b1, b2, op, modrm]);
}

pub(super) fn emit_shift_preheader_x64(code: &mut Vec<u8>, m: SimdMapMatch) {
    if m.kind != SimdMapKind::I64 || !matches!(m.op, SimdMapOp::Shl | SimdMapOp::Shr) {
        return;
    }
    if m.op == SimdMapOp::Shr {
        emit_vpxor_ymm_zero(code, 8);
    }
    if matches!(m.rhs, MapOperand::Array(_)) {
        emit_mov_imm_x64(code, 0, 63);
        emit_vmovq_to_xmm(code, 9, 0);
        emit_vpbroadcastq_ymm(code, 9, 9);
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
        emit_vex_256_0f38_w(code, true, 0x47, k, s1, cnt);
        return;
    }
    emit_vex_256_0f38_w(code, false, 0x37, 11, 8, s1);
    emit_vex_256_0f(code, true, 0xef, k, s1, 11);
    emit_vex_256_0f38_w(code, true, 0x45, k, k, cnt);
    emit_vex_256_0f(code, true, 0xef, k, k, 11);
}
