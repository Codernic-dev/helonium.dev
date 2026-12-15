// SPDX-License-Identifier: Apache-2.0

use super::leb128::write_u32_leb128;

pub const SEC_TYPE: u8 = 1;
pub const SEC_IMPORT: u8 = 2;
pub const SEC_FUNC: u8 = 3;
pub const SEC_MEMORY: u8 = 5;
pub const SEC_GLOBAL: u8 = 6;
pub const SEC_EXPORT: u8 = 7;
pub const SEC_CODE: u8 = 10;
pub const SEC_DATA: u8 = 11;

pub const VAL_I32: u8 = 0x7F;
pub const VAL_I64: u8 = 0x7E;
pub const VAL_F64: u8 = 0x7C;
pub const BLOCK_EMPTY: u8 = 0x40;

pub fn emit_section(section_id: u8, payload: &[u8], out: &mut Vec<u8>) {
    out.push(section_id);
    write_u32_leb128(payload.len() as u32, out);
    out.extend_from_slice(payload);
}

pub fn emit_str(s: &str, out: &mut Vec<u8>) {
    write_u32_leb128(s.len() as u32, out);
    out.extend_from_slice(s.as_bytes());
}

pub fn emit_func_type(params: &[u8], results: &[u8], out: &mut Vec<u8>) {
    out.push(0x60);
    write_u32_leb128(params.len() as u32, out);
    out.extend_from_slice(params);
    write_u32_leb128(results.len() as u32, out);
    out.extend_from_slice(results);
}

pub fn emit_memory_section(min_pages: u32, out: &mut Vec<u8>) {
    let mut payload = Vec::with_capacity(8);
    write_u32_leb128(1, &mut payload);
    payload.push(0x00);
    write_u32_leb128(min_pages, &mut payload);
    emit_section(SEC_MEMORY, &payload, out);
}

pub fn emit_global_mut_i32(init_val: i32, out: &mut Vec<u8>) {
    out.push(VAL_I32);
    out.push(0x01);
    out.push(0x41);
    super::leb128::write_i32_leb128(init_val, out);
    out.push(0x0B);
}

pub fn emit_global_mut_i64(init_val: i64, out: &mut Vec<u8>) {
    out.push(VAL_I64);
    out.push(0x01);
    out.push(0x42);
    super::leb128::write_i64_leb128(init_val, out);
    out.push(0x0B);
}
