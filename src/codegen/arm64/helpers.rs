// SPDX-License-Identifier: Apache-2.0

use super::blob::FixupKind;
use super::encoding::{
    enc_add_imm12, enc_add_from_sp_imm12, enc_movz, enc_orr_mov, enc_str64_uimm, enc_strb_uimm,
    enc_sub_imm12, enc_sub_reg, enc_sub_sp_imm12,
};

pub fn emit_entry_helpers(words: &mut Vec<u32>, is_macos: bool) -> (usize, usize) {
    let helper_exit_off = words.len() * 4;
    if is_macos {
        words.push(enc_movz(16, 1, 0));
        words.push(0xd400_1001);
    } else {
        words.push(enc_movz(8, 93, 0));
        words.push(0xd400_0001);
    }
    words.push(0xd420_0000);
    let helper_write_off = words.len() * 4;
    words.push(enc_orr_mov(2, 1));
    words.push(enc_orr_mov(1, 0));
    words.push(enc_movz(0, 1, 0));
    if is_macos {
        words.push(enc_movz(16, 4, 0));
        words.push(0xd400_1001);
    } else {
        words.push(enc_movz(8, 64, 0));
        words.push(0xd400_0001);
    }
    words.push(0xd65f_03c0);
    (helper_exit_off, helper_write_off)
}

pub fn emit_code_addr(
    words: &mut Vec<u32>,
    fixups: &mut Vec<FixupKind>,
    rd: u32,
    target_byte_off: usize,
) {
    let adrp_idx = words.len();
    words.push(0x9000_0000 | rd);
    let add_idx = words.len();
    words.push(0x9100_0000 | (rd << 5) | rd);
    fixups.push(FixupKind::CodeAddr {
        adrp_idx,
        add_idx,
        target_byte_off,
    });
}

fn emit_print_i64_digits(words: &mut Vec<u32>) {
    words.push(enc_movz(13, 10, 0));
    let loop_idx = words.len();
    words.push(0x9ac0_0800 | (13 << 16) | (9 << 5) | 14);
    words.push(0x9b00_8000 | (13 << 16) | (9 << 10) | (14 << 5) | 15);
    words.push(enc_add_imm12(15, 15, 48));
    words.push(enc_sub_imm12(11, 11, 1));
    words.push(enc_strb_uimm(15, 11, 0));
    words.push(enc_orr_mov(9, 14));
    let back_delta = (loop_idx as i32) - (words.len() as i32);
    words.push(0xb500_0000 | (((back_delta as u32) & 0x7ffff) << 5) | 9);

    words.push(0xb400_0000 | (4 << 5) | 12);
    words.push(enc_movz(15, 45, 0));
    words.push(enc_sub_imm12(11, 11, 1));
    words.push(enc_strb_uimm(15, 11, 0));
}

pub fn emit_print_i64_helper(
    words: &mut Vec<u32>,
    helper_write_off: usize,
    fixups: &mut Vec<FixupKind>,
) {
    words.push(0xa9bf_7bfd);
    words.push(0x9100_03fd);
    words.push(enc_sub_sp_imm12(32));

    words.push(enc_orr_mov(9, 0));
    words.push(enc_add_from_sp_imm12(10, 30));
    words.push(enc_orr_mov(11, 10));
    words.push(enc_movz(12, 0, 0));

    words.push(0xb400_0000 | (4 << 5) | 1);
    words.push(enc_movz(13, 10, 0));
    words.push(enc_strb_uimm(13, 10, 0));
    words.push(enc_add_imm12(10, 10, 1));

    words.push(0xf100_013f);
    words.push(0x5400_000a | (3 << 5));
    words.push(enc_sub_reg(9, 31, 9));
    words.push(enc_movz(12, 1, 0));

    emit_print_i64_digits(words);

    words.push(enc_orr_mov(0, 11));
    words.push(enc_sub_reg(1, 10, 11));
    let bl_w = words.len();
    words.push(0x9400_0000);
    fixups.push(FixupKind::HelperCall {
        inst_idx: bl_w,
        helper_byte_off: helper_write_off,
    });
    words.push(0x9100_03bf);
    words.push(0xa8c1_7bfd);
    words.push(0xd65f_03c0);
}

fn emit_bool_text_branches(
    words: &mut Vec<u32>,
    true_str_id: u32,
    false_str_id: u32,
    fixups: &mut Vec<FixupKind>,
) {
    words.push(0xb400_0000 | (5 << 5));
    let adrp_t = words.len();
    words.push(0x9000_0000);
    let add_t = words.len();
    words.push(0x9100_0000);
    fixups.push(FixupKind::StrAddr { adrp_idx: adrp_t, add_idx: add_t, str_id: true_str_id });
    words.push(enc_movz(1, 4, 0));
    words.push(0x1400_0000 | 4);

    let adrp_f = words.len();
    words.push(0x9000_0000);
    let add_f = words.len();
    words.push(0x9100_0000);
    fixups.push(FixupKind::StrAddr { adrp_idx: adrp_f, add_idx: add_f, str_id: false_str_id });
    words.push(enc_movz(1, 5, 0));
}

pub fn emit_print_bool_helper(
    words: &mut Vec<u32>,
    helper_write_off: usize,
    true_str_id: u32,
    false_str_id: u32,
    nl_str_id: u32,
    fixups: &mut Vec<FixupKind>,
) {
    words.push(0xa9bf_7bfd);
    words.push(0x9100_03fd);
    words.push(enc_sub_sp_imm12(16));
    words.push(enc_str64_uimm(1, 31, 0));

    emit_bool_text_branches(words, true_str_id, false_str_id, fixups);

    let bl_w1 = words.len();
    words.push(0x9400_0000);
    fixups.push(FixupKind::HelperCall { inst_idx: bl_w1, helper_byte_off: helper_write_off });

    words.push(super::encoding::enc_ldr64_uimm(9, 31, 0));
    words.push(0xb400_0000 | (5 << 5) | 9);
    let adrp_nl = words.len();
    words.push(0x9000_0000);
    let add_nl = words.len();
    words.push(0x9100_0000);
    fixups.push(FixupKind::StrAddr { adrp_idx: adrp_nl, add_idx: add_nl, str_id: nl_str_id });
    words.push(enc_movz(1, 1, 0));
    let bl_w2 = words.len();
    words.push(0x9400_0000);
    fixups.push(FixupKind::HelperCall { inst_idx: bl_w2, helper_byte_off: helper_write_off });

    words.push(0x9100_03bf);
    words.push(0xa8c1_7bfd);
    words.push(0xd65f_03c0);
}
