// SPDX-License-Identifier: Apache-2.0

use super::blob::Fixup;
use super::encoding::{emit_call_placeholder, emit_jmp_placeholder};
use super::module::OsAbi;

fn emit_unix_write_helper(code: &mut Vec<u8>, is_linux: bool) {
    code.extend_from_slice(&[0x57, 0x56, 0x48, 0x89, 0xce, 0xbf, 1, 0, 0, 0]);
    if is_linux {
        code.extend_from_slice(&[0xb8, 1, 0, 0, 0]);
    } else {
        code.extend_from_slice(&[0xb8, 0x04, 0x00, 0x00, 0x02]);
    }
    code.extend_from_slice(&[0x0f, 0x05, 0x5e, 0x5f, 0xc3]);
}

fn emit_win_write_helper(code: &mut Vec<u8>, fixups: &mut Vec<Fixup>) {
    code.extend_from_slice(&[0x55, 0x48, 0x89, 0xe5, 0x48, 0x83, 0xec, 0x40]);
    code.extend_from_slice(&[0x48, 0x89, 0x4d, 0xf8, 0x48, 0x89, 0x55, 0xf0]);
    code.extend_from_slice(&[0xb9, 0xf5, 0xff, 0xff, 0xff, 0xff, 0x15]);
    let d_std = code.len();
    code.extend_from_slice(&[0, 0, 0, 0]);
    fixups.push(Fixup::WinIat { disp_pos: d_std, slot_idx: 0 });
    code.extend_from_slice(&[0x48, 0x89, 0xc1, 0x48, 0x8b, 0x55, 0xf8]);
    code.extend_from_slice(&[0x4c, 0x8b, 0x45, 0xf0, 0x4c, 0x8d, 0x4d, 0xe8]);
    code.extend_from_slice(&[0x48, 0xc7, 0x44, 0x24, 0x20, 0, 0, 0, 0, 0xff, 0x15]);
    let d_wr = code.len();
    code.extend_from_slice(&[0, 0, 0, 0]);
    fixups.push(Fixup::WinIat { disp_pos: d_wr, slot_idx: 1 });
    code.extend_from_slice(&[0x48, 0x89, 0xec, 0x5d, 0xc3]);
}

pub fn emit_write_helper(code: &mut Vec<u8>, abi: OsAbi, fixups: &mut Vec<Fixup>) -> usize {
    let helper_write_off = code.len();
    match abi {
        OsAbi::Linux => emit_unix_write_helper(code, true),
        OsAbi::Macos => emit_unix_write_helper(code, false),
        OsAbi::Windows => emit_win_write_helper(code, fixups),
    }
    helper_write_off
}

pub fn emit_exit_helper(code: &mut Vec<u8>, abi: OsAbi, fixups: &mut Vec<Fixup>) -> usize {
    let helper_exit_off = code.len();
    match abi {
        OsAbi::Linux => {
            code.extend_from_slice(&[0x48, 0x89, 0xcf]);
            code.extend_from_slice(&[0xb8, 60, 0, 0, 0]);
            code.extend_from_slice(&[0x0f, 0x05]);
        }
        OsAbi::Macos => {
            code.extend_from_slice(&[0x48, 0x89, 0xcf]);
            code.extend_from_slice(&[0xb8, 0x01, 0x00, 0x00, 0x02]);
            code.extend_from_slice(&[0x0f, 0x05]);
        }
        OsAbi::Windows => {
            code.extend_from_slice(&[0x48, 0x83, 0xe4, 0xf0]);
            code.extend_from_slice(&[0x48, 0x83, 0xec, 0x20]);
            code.extend_from_slice(&[0xff, 0x15]);
            let disp_pos = code.len();
            code.extend_from_slice(&[0, 0, 0, 0]);
            fixups.push(Fixup::WinIat { disp_pos, slot_idx: 2 });
        }
    }
    code.push(0xcc);
    helper_exit_off
}

fn emit_print_i64_digits(code: &mut Vec<u8>) {
    code.extend_from_slice(&[0x41, 0xbb, 10, 0, 0, 0]);
    let loop_top = code.len();
    code.extend_from_slice(&[0x31, 0xd2]);
    code.extend_from_slice(&[0x49, 0xf7, 0xf3]);
    code.extend_from_slice(&[0x80, 0xc2, b'0']);
    code.extend_from_slice(&[0x49, 0xff, 0xc9]);
    code.extend_from_slice(&[0x41, 0x88, 0x11]);
    code.extend_from_slice(&[0x48, 0x85, 0xc0]);
    let jnz_rel = (loop_top as isize - (code.len() + 2) as isize) as i8;
    code.extend_from_slice(&[0x75, jnz_rel as u8]);

    code.extend_from_slice(&[0x45, 0x84, 0xd2]);
    code.extend_from_slice(&[0x74, 0x07]);
    code.extend_from_slice(&[0x49, 0xff, 0xc9]);
    code.extend_from_slice(&[0x41, 0xc6, 0x01, b'-']);
}

pub fn emit_print_i64_x64(code: &mut Vec<u8>, helper_write_off: usize, fixups: &mut Vec<Fixup>) {
    code.push(0x55);
    code.extend_from_slice(&[0x48, 0x89, 0xe5]);
    code.extend_from_slice(&[0x48, 0x83, 0xec, 0x30]);
    code.extend_from_slice(&[0x48, 0x89, 0xc8]);
    code.extend_from_slice(&[0x4c, 0x8d, 0x45, 0xfc]);
    code.extend_from_slice(&[0x4d, 0x89, 0xc1]);
    code.extend_from_slice(&[0x45, 0x31, 0xd2]);

    code.extend_from_slice(&[0x48, 0x85, 0xd2]);
    code.extend_from_slice(&[0x74, 0x08]);
    code.extend_from_slice(&[0x41, 0xc6, 0x00, 10]);
    code.extend_from_slice(&[0x49, 0xff, 0xc0]);
    code.push(0x90);

    code.extend_from_slice(&[0x48, 0x85, 0xc0]);
    code.extend_from_slice(&[0x7d, 0x06]);
    code.extend_from_slice(&[0x48, 0xf7, 0xd8]);
    code.extend_from_slice(&[0x41, 0xb2, 0x01]);

    emit_print_i64_digits(code);

    code.extend_from_slice(&[0x4c, 0x89, 0xc9]);
    code.extend_from_slice(&[0x4c, 0x89, 0xc2]);
    code.extend_from_slice(&[0x4c, 0x29, 0xca]);
    let cdisp = emit_call_placeholder(code);
    fixups.push(Fixup::Rel32 { disp_pos: cdisp, target_off: helper_write_off });
    code.extend_from_slice(&[0x48, 0x89, 0xec]);
    code.push(0x5d);
    code.push(0xc3);
}

fn emit_bool_strings(
    code: &mut Vec<u8>,
    true_str_id: u32,
    false_str_id: u32,
    fixups: &mut Vec<Fixup>,
) -> (usize, usize) {
    code.extend_from_slice(&[0x48, 0x85, 0xc9]);
    code.extend_from_slice(&[0x0f, 0x84]);
    let jz_disp = code.len();
    code.extend_from_slice(&[0, 0, 0, 0]);

    code.extend_from_slice(&[0x48, 0x8d, 0x0d]);
    let d_true = code.len();
    code.extend_from_slice(&[0, 0, 0, 0]);
    fixups.push(Fixup::StrRip { disp_pos: d_true, str_id: true_str_id });
    code.extend_from_slice(&[0xba, 4, 0, 0, 0]);
    let jmp_write = emit_jmp_placeholder(code);

    let false_off = code.len();
    fixups.push(Fixup::Rel32 { disp_pos: jz_disp, target_off: false_off });
    code.extend_from_slice(&[0x48, 0x8d, 0x0d]);
    let d_false = code.len();
    code.extend_from_slice(&[0, 0, 0, 0]);
    fixups.push(Fixup::StrRip { disp_pos: d_false, str_id: false_str_id });
    code.extend_from_slice(&[0xba, 5, 0, 0, 0]);
    (jmp_write, code.len())
}

pub fn emit_print_bool_x64(
    code: &mut Vec<u8>,
    helper_write_off: usize,
    true_str_id: u32,
    false_str_id: u32,
    nl_str_id: u32,
    fixups: &mut Vec<Fixup>,
) {
    code.push(0x55);
    code.extend_from_slice(&[0x48, 0x89, 0xe5]);
    code.extend_from_slice(&[0x48, 0x83, 0xec, 0x10]);
    code.extend_from_slice(&[0x48, 0x89, 0x55, 0xf8]);

    let (jmp_write, do_write_off) = emit_bool_strings(code, true_str_id, false_str_id, fixups);
    fixups.push(Fixup::Rel32 { disp_pos: jmp_write, target_off: do_write_off });
    let cw1 = emit_call_placeholder(code);
    fixups.push(Fixup::Rel32 { disp_pos: cw1, target_off: helper_write_off });

    code.extend_from_slice(&[0x48, 0x8b, 0x45, 0xf8]);
    code.extend_from_slice(&[0x48, 0x85, 0xc0]);
    code.extend_from_slice(&[0x0f, 0x84]);
    let jz_done = code.len();
    code.extend_from_slice(&[0, 0, 0, 0]);

    code.extend_from_slice(&[0x48, 0x8d, 0x0d]);
    let d_nl = code.len();
    code.extend_from_slice(&[0, 0, 0, 0]);
    fixups.push(Fixup::StrRip { disp_pos: d_nl, str_id: nl_str_id });
    code.extend_from_slice(&[0xba, 1, 0, 0, 0]);
    let cw2 = emit_call_placeholder(code);
    fixups.push(Fixup::Rel32 { disp_pos: cw2, target_off: helper_write_off });

    let done_off = code.len();
    fixups.push(Fixup::Rel32 { disp_pos: jz_done, target_off: done_off });
    code.extend_from_slice(&[0x48, 0x89, 0xec]);
    code.push(0x5d);
    code.push(0xc3);
}
