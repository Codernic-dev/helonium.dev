// SPDX-License-Identifier: Apache-2.0

pub const ARENA_BASE: u64 = 0x0050_0000;

pub fn emit_x64_alloc_helper(code: &mut Vec<u8>) -> usize {
    let off = code.len();
    code.extend_from_slice(&[0x49, 0xb8]);
    code.extend_from_slice(&ARENA_BASE.to_le_bytes());
    code.extend_from_slice(&[
        0x49, 0x8b, 0x00, 0x48, 0x85, 0xc0, 0x75, 0x04, 0x49, 0x8d, 0x40, 0x40,
        0x48, 0x89, 0xc1, 0x48, 0x01, 0xf8, 0x48, 0x83, 0xc0, 0x0f, 0x48, 0x83,
        0xe0, 0xf0, 0x49, 0x89, 0x00, 0x48, 0x89, 0xc8, 0xc3,
    ]);
    off
}

pub fn emit_x64_memcpy_helper(code: &mut Vec<u8>) -> usize {
    let off = code.len();
    code.extend_from_slice(&[
        0x51, 0x57, 0x56, 0x48, 0x89, 0xd1, 0xf3, 0xa4, 0x5e, 0x5f, 0x59, 0xc3,
    ]);
    off
}

pub fn emit_x64_memcmp_helper(code: &mut Vec<u8>) -> usize {
    let off = code.len();
    code.extend_from_slice(&[
        0x51, 0x57, 0x56, 0x48, 0x89, 0xd1, 0xf3, 0xa6, 0x75, 0x07, 0xb8, 0x01,
        0x00, 0x00, 0x00, 0xeb, 0x02, 0x31, 0xc0, 0x5e, 0x5f, 0x59, 0xc3,
    ]);
    off
}

pub fn emit_x64_syscall_helpers(code: &mut Vec<u8>) -> (usize, usize, usize, usize) {
    let openat_off = code.len();
    code.extend_from_slice(&[
        0x49, 0x89, 0xd2, 0x48, 0x89, 0xf2, 0x48, 0x89, 0xfe, 0xbf, 0x9c, 0xff,
        0xff, 0xff, 0xb8, 0x01, 0x01, 0x00, 0x00, 0x0f, 0x05, 0xc3,
    ]);
    let read_off = code.len();
    code.extend_from_slice(&[0x31, 0xc0, 0x0f, 0x05, 0xc3]);
    let write_off = code.len();
    code.extend_from_slice(&[0xb8, 0x01, 0x00, 0x00, 0x00, 0x0f, 0x05, 0xc3]);
    let close_off = code.len();
    code.extend_from_slice(&[0xb8, 0x03, 0x00, 0x00, 0x00, 0x0f, 0x05, 0xc3]);
    (openat_off, read_off, write_off, close_off)
}

pub fn emit_x64_faccess_unlink_helpers(code: &mut Vec<u8>) -> (usize, usize) {
    let faccess_off = code.len();
    code.extend_from_slice(&[
        0x45, 0x31, 0xd2, 0x31, 0xd2, 0x48, 0x89, 0xfe, 0xbf, 0x9c, 0xff, 0xff,
        0xff, 0xb8, 0x0d, 0x01, 0x00, 0x00, 0x0f, 0x05, 0xc3,
    ]);
    let unlink_off = code.len();
    code.extend_from_slice(&[
        0x31, 0xd2, 0x48, 0x89, 0xfe, 0xbf, 0x9c, 0xff, 0xff, 0xff, 0xb8,
        0x07, 0x01, 0x00, 0x00, 0x0f, 0x05, 0xc3,
    ]);
    (faccess_off, unlink_off)
}

pub fn patch_rel32(code: &mut [u8], disp_pos: usize, target_off: usize) {
    let rel = (target_off as i64 - (disp_pos + 4) as i64) as i32;
    code[disp_pos..disp_pos + 4].copy_from_slice(&rel.to_le_bytes());
}

pub fn patch_rel32_curr(code: &mut [u8], disp_pos: usize) {
    let curr = code.len();
    let rel = (curr as i64 - (disp_pos + 4) as i64) as i32;
    code[disp_pos..disp_pos + 4].copy_from_slice(&rel.to_le_bytes());
}

pub fn emit_cmp_op(code: &mut Vec<u8>, op: u32) -> usize {
    code.extend_from_slice(&[0x81, 0xfb]);
    code.extend_from_slice(&op.to_le_bytes());
    code.extend_from_slice(&[0x0f, 0x85, 0, 0, 0, 0]);
    code.len() - 4
}

pub fn emit_jmp_epilogue(code: &mut Vec<u8>, jmps: &mut Vec<usize>) {
    code.push(0xe9);
    let pos = code.len();
    code.extend_from_slice(&[0, 0, 0, 0]);
    jmps.push(pos);
}

pub fn emit_cstr_copy(code: &mut Vec<u8>, alloc_off: usize, memcpy_off: usize) -> usize {
    let off = code.len();
    code.extend_from_slice(&[0x41, 0x54, 0x41, 0x55]);
    code.extend_from_slice(&[0x49, 0x89, 0xfc, 0x49, 0x89, 0xf5]);
    code.extend_from_slice(&[0x48, 0x8d, 0x7e, 0x01]);
    let c1 = crate::codegen::x86_64::encoding::emit_call_placeholder(code);
    patch_rel32(code, c1, alloc_off);
    code.extend_from_slice(&[0x48, 0x89, 0xc7, 0x4c, 0x89, 0xe6, 0x4c, 0x89, 0xea]);
    let c2 = crate::codegen::x86_64::encoding::emit_call_placeholder(code);
    patch_rel32(code, c2, memcpy_off);
    code.extend_from_slice(&[0x42, 0xc6, 0x04, 0x28, 0x00]);
    code.extend_from_slice(&[0x41, 0x5d, 0x41, 0x5c, 0xc3]);
    off
}

pub fn emit_op_fs_write(
    code: &mut Vec<u8>,
    cstr_off: usize,
    open_off: usize,
    write_off: usize,
    close_off: usize,
) {
    code.extend_from_slice(&[0x49, 0x8b, 0x3e, 0x49, 0x8b, 0x76, 0x08]);
    let c1 = crate::codegen::x86_64::encoding::emit_call_placeholder(code);
    patch_rel32(code, c1, cstr_off);
    code.extend_from_slice(&[
        0x48, 0x89, 0xc7, 0xbe, 0x41, 0x02, 0x00, 0x00, 0xba, 0xa4, 0x01, 0x00, 0x00,
    ]);
    let c2 = crate::codegen::x86_64::encoding::emit_call_placeholder(code);
    patch_rel32(code, c2, open_off);
    code.extend_from_slice(&[0x49, 0x89, 0xc4, 0x48, 0x85, 0xc0, 0x78, 0x1f]);
    code.extend_from_slice(&[0x4c, 0x89, 0xe7, 0x49, 0x8b, 0x76, 0x10, 0x49, 0x8b, 0x56, 0x18]);
    let c3 = crate::codegen::x86_64::encoding::emit_call_placeholder(code);
    patch_rel32(code, c3, write_off);
    code.extend_from_slice(&[0x4c, 0x89, 0xe7]);
    let c4 = crate::codegen::x86_64::encoding::emit_call_placeholder(code);
    patch_rel32(code, c4, close_off);
    code.extend_from_slice(&[0xb8, 0x01, 0x00, 0x00, 0x00, 0xeb, 0x02, 0x31, 0xc0]);
}

pub fn emit_op_fs_exists(code: &mut Vec<u8>, cstr_off: usize, faccess_off: usize) {
    code.extend_from_slice(&[0x49, 0x8b, 0x3e, 0x49, 0x8b, 0x76, 0x08]);
    let c1 = crate::codegen::x86_64::encoding::emit_call_placeholder(code);
    patch_rel32(code, c1, cstr_off);
    code.extend_from_slice(&[0x48, 0x89, 0xc7]);
    let c2 = crate::codegen::x86_64::encoding::emit_call_placeholder(code);
    patch_rel32(code, c2, faccess_off);
    code.extend_from_slice(&[0x48, 0x85, 0xc0, 0x0f, 0x94, 0xc0, 0x0f, 0xb6, 0xc0]);
}

pub fn emit_op_fs_remove(code: &mut Vec<u8>, cstr_off: usize, unlink_off: usize) {
    code.extend_from_slice(&[0x49, 0x8b, 0x3e, 0x49, 0x8b, 0x76, 0x08]);
    let c1 = crate::codegen::x86_64::encoding::emit_call_placeholder(code);
    patch_rel32(code, c1, cstr_off);
    code.extend_from_slice(&[0x48, 0x89, 0xc7]);
    let c2 = crate::codegen::x86_64::encoding::emit_call_placeholder(code);
    patch_rel32(code, c2, unlink_off);
    code.extend_from_slice(&[0x48, 0x85, 0xc0, 0x0f, 0x94, 0xc0, 0x0f, 0xb6, 0xc0]);
}

pub fn emit_op_fs_read(
    code: &mut Vec<u8>,
    alloc_off: usize,
    cstr_off: usize,
    open_off: usize,
    read_off: usize,
    close_off: usize,
) {
    code.extend_from_slice(&[0x49, 0x8b, 0x3e, 0x49, 0x8b, 0x76, 0x08]);
    let c1 = crate::codegen::x86_64::encoding::emit_call_placeholder(code);
    patch_rel32(code, c1, cstr_off);
    code.extend_from_slice(&[0x48, 0x89, 0xc7, 0x31, 0xf6, 0x31, 0xd2]);
    let c2 = crate::codegen::x86_64::encoding::emit_call_placeholder(code);
    patch_rel32(code, c2, open_off);
    code.extend_from_slice(&[0x49, 0x89, 0xc4, 0x48, 0x85, 0xc0, 0x78, 0x36]);
    code.extend_from_slice(&[0xbf, 0x00, 0x00, 0x01, 0x00]);
    let c3 = crate::codegen::x86_64::encoding::emit_call_placeholder(code);
    patch_rel32(code, c3, alloc_off);
    code.extend_from_slice(&[
        0x49, 0x89, 0xc5, 0x4c, 0x89, 0xe7, 0x4c, 0x89, 0xee, 0xba, 0x00, 0x00, 0x01, 0x00,
    ]);
    let c4 = crate::codegen::x86_64::encoding::emit_call_placeholder(code);
    patch_rel32(code, c4, read_off);
    code.extend_from_slice(&[0x49, 0x89, 0xc2, 0x4c, 0x89, 0xe7]);
    let c5 = crate::codegen::x86_64::encoding::emit_call_placeholder(code);
    patch_rel32(code, c5, close_off);
    code.extend_from_slice(&[
        0x4d, 0x89, 0x2f, 0x4d, 0x89, 0x57, 0x08, 0xb8, 0x01, 0x00, 0x00, 0x00, 0xeb, 0x11,
        0x49, 0xc7, 0x07, 0x00, 0x00, 0x00, 0x00,
        0x49, 0xc7, 0x47, 0x08, 0x00, 0x00, 0x00, 0x00,
        0x31, 0xc0,
    ]);
}

pub fn emit_op_str_eq(code: &mut Vec<u8>, memcmp_off: usize) {
    code.extend_from_slice(&[0x49, 0x8b, 0x56, 0x08, 0x49, 0x39, 0x56, 0x18, 0x75, 0x1a]);
    code.extend_from_slice(&[0x48, 0x85, 0xd2, 0x74, 0x0e]);
    code.extend_from_slice(&[0x49, 0x8b, 0x3e, 0x49, 0x8b, 0x76, 0x10]);
    let c = crate::codegen::x86_64::encoding::emit_call_placeholder(code);
    patch_rel32(code, c, memcmp_off);
    code.extend_from_slice(&[0xeb, 0x09, 0xb8, 0x01, 0x00, 0x00, 0x00, 0xeb, 0x02, 0x31, 0xc0]);
}
