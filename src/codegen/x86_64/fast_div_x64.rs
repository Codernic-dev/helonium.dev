// SPDX-License-Identifier: Apache-2.0

use super::fast_emit::emit_mov_imm_x64;
use super::regalloc_x64::{emit_load_vreg_x64, emit_store_vreg_x64, lookup_vloc};
use crate::ir::opt::regalloc::VLoc;
use crate::ir::{IrBinOp, VReg};

pub fn magic_signed64(d: i64) -> (i64, u32) {
    let two63: u128 = 1u128 << 63;
    let ad = d as u128;
    let anc = two63 - 1 - (two63 % ad);
    let (mut p, mut q1, mut r1) = (63u32, two63 / anc, two63 % anc);
    let (mut q2, mut r2) = (two63 / ad, two63 % ad);
    loop {
        p += 1;
        q1 <<= 1;
        r1 <<= 1;
        if r1 >= anc { q1 += 1; r1 -= anc; }
        q2 <<= 1;
        r2 <<= 1;
        if r2 >= ad { q2 += 1; r2 -= ad; }
        if q1 >= ad - r2 && !(q1 == ad - r2 && r1 == 0) { break; }
    }
    ((q2 + 1) as i64, p - 64)
}

fn emit_div1(code: &mut Vec<u8>, stack: u32, op: IrBinOp, dst: VReg, lhs: VReg) {
    if op == IrBinOp::Div {
        emit_load_vreg_x64(code, stack, 0, lhs);
        emit_store_vreg_x64(code, stack, dst, 0);
    } else if let Some(VLoc::Reg(dh)) = lookup_vloc(dst) {
        emit_mov_imm_x64(code, dh, 0);
    } else {
        emit_mov_imm_x64(code, 0, 0);
        emit_store_vreg_x64(code, stack, dst, 0);
    }
}

fn emit_pow2_div_rem(code: &mut Vec<u8>, stack: u32, op: IrBinOp, dst: VReg, lhs: VReg, k: u32) {
    emit_load_vreg_x64(code, stack, 0, lhs);
    code.extend_from_slice(&[0x48, 0x99]);
    code.extend_from_slice(&[0x48, 0xc1, 0xea, (64 - k) as u8]);
    code.extend_from_slice(&[0x48, 0x01, 0xc2]);
    code.extend_from_slice(&[0x48, 0xc1, 0xfa, k as u8]);
    if op == IrBinOp::Div {
        emit_store_vreg_x64(code, stack, dst, 2);
        return;
    }
    code.extend_from_slice(&[0x48, 0x89, 0xd1]);
    code.extend_from_slice(&[0x48, 0xc1, 0xe1, k as u8]);
    emit_load_vreg_x64(code, stack, 0, lhs);
    code.extend_from_slice(&[0x48, 0x29, 0xc8]);
    emit_store_vreg_x64(code, stack, dst, 0);
}

fn emit_rem_from_quotient(code: &mut Vec<u8>, stack: u32, dst: VReg, lhs: VReg, d: i64) {
    if let Ok(d32) = i32::try_from(d) {
        code.extend_from_slice(&[0x48, 0x69, 0xca]);
        code.extend_from_slice(&d32.to_le_bytes());
    } else {
        emit_mov_imm_x64(code, 0, d);
        code.extend_from_slice(&[0x48, 0x0f, 0xaf, 0xc2]);
        code.extend_from_slice(&[0x48, 0x89, 0xc1]);
    }
    emit_load_vreg_x64(code, stack, 0, lhs);
    code.extend_from_slice(&[0x48, 0x29, 0xc8]);
    emit_store_vreg_x64(code, stack, dst, 0);
}

pub fn emit_const_div_rem_x64(
    code: &mut Vec<u8>,
    stack: u32,
    op: IrBinOp,
    dst: VReg,
    lhs: VReg,
    d: i64,
) -> bool {
    if d <= 0 { return false; }
    if d == 1 { emit_div1(code, stack, op, dst, lhs); return true; }
    if (d as u64).is_power_of_two() {
        emit_pow2_div_rem(code, stack, op, dst, lhs, d.trailing_zeros());
        return true;
    }
    let (magic, shift) = magic_signed64(d);
    emit_load_vreg_x64(code, stack, 0, lhs);
    emit_mov_imm_x64(code, 1, magic);
    code.extend_from_slice(&[0x48, 0xf7, 0xe9]);
    if magic < 0 {
        emit_load_vreg_x64(code, stack, 0, lhs);
        code.extend_from_slice(&[0x48, 0x01, 0xc2]);
    }
    if shift > 0 { code.extend_from_slice(&[0x48, 0xc1, 0xfa, shift as u8]); }
    if magic >= 0 { emit_load_vreg_x64(code, stack, 0, lhs); }
    code.extend_from_slice(&[0x48, 0xc1, 0xe8, 63, 0x48, 0x01, 0xc2]);
    if op == IrBinOp::Div { emit_store_vreg_x64(code, stack, dst, 2); }
    else { emit_rem_from_quotient(code, stack, dst, lhs, d); }
    true
}

#[cfg(test)]
mod tests {
    use crate::run_source_jit;
    #[test]
    fn fast_const_div_rem_signed_exactness() {
        let src = concat!(
            "fn f(x: i64) -> i64 { (x / 7) + (x % 7) + (x / 8) + (x % 8) + (x / 5) + (x % 5) + (x / 2147483647) + (x % 2147483647) }\n",
            "fn main() -> i64 {\n",
            "    assert_eq(f(0), 0);\n",
            "    assert_eq(f(2147483647), 306783378 + 1 + 268435455 + 7 + 429496729 + 2 + 1 + 0);\n",
            "    assert_eq(f(-25), -3 - 4 - 3 - 1 - 5 + 0 + 0 - 25);\n",
            "    assert_eq(f(-1), -4);\n",
            "    assert_eq(f(-2147483648), -306783378 - 2 - 268435456 + 0 - 429496729 - 3 - 1 - 1);\n",
            "    0\n}\n",
        );
        let res = run_source_jit(src, vec![]);
        assert!(res.is_ok(), "jit failed: {:?}", res);
        assert_eq!(res.map(|r| r.1).unwrap_or(-1), 0);
    }
}