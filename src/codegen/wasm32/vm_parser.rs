// SPDX-License-Identifier: Apache-2.0

use super::leb128::{read_i32_leb128, read_u32_leb128};

#[derive(Default)]
pub struct ParsedModule {
    pub types: Vec<(Vec<u8>, Vec<u8>)>,
    pub imports: Vec<(String, String, u32)>,
    pub func_types: Vec<u32>,
    pub exports: Vec<(String, u8, u32)>,
    pub code_bodies: Vec<Vec<u8>>,
    pub data_segments: Vec<(u32, Vec<u8>)>,
}

pub fn parse_wasm_bytes(bytes: &[u8]) -> Result<ParsedModule, String> {
    if bytes.len() < 8 || &bytes[..4] != b"\0asm" || &bytes[4..8] != b"\x01\0\0\0" {
        return Err("invalid WASM magic or version".to_string());
    }
    let mut offset = 8usize;
    let mut module = ParsedModule::default();
    while offset < bytes.len() {
        let sec_id = bytes[offset];
        offset += 1;
        let sec_len = read_u32_leb128(bytes, &mut offset)? as usize;
        let sec_end = offset + sec_len;
        if sec_end > bytes.len() { return Err("section out of bounds".into()); }
        parse_section(sec_id, &bytes[offset..sec_end], &mut module)?;
        offset = sec_end;
    }
    Ok(module)
}

fn parse_section(sec_id: u8, data: &[u8], m: &mut ParsedModule) -> Result<(), String> {
    let mut off = 0usize;
    match sec_id {
        1 => parse_types(data, &mut off, m)?,
        2 => parse_imports(data, &mut off, m)?,
        3 => parse_funcs(data, &mut off, m)?,
        7 => parse_exports(data, &mut off, m)?,
        10 => parse_code(data, &mut off, m)?,
        11 => parse_data(data, &mut off, m)?,
        _ => {}
    }
    Ok(())
}

fn parse_types(data: &[u8], off: &mut usize, m: &mut ParsedModule) -> Result<(), String> {
    let count = read_u32_leb128(data, off)? as usize;
    for _ in 0..count {
        if *off < data.len() && data[*off] == 0x60 { *off += 1; }
        let p_count = read_u32_leb128(data, off)? as usize;
        let params = data[*off..*off + p_count].to_vec();
        *off += p_count;
        let r_count = read_u32_leb128(data, off)? as usize;
        let results = data[*off..*off + r_count].to_vec();
        *off += r_count;
        m.types.push((params, results));
    }
    Ok(())
}

fn parse_imports(data: &[u8], off: &mut usize, m: &mut ParsedModule) -> Result<(), String> {
    let count = read_u32_leb128(data, off)? as usize;
    for _ in 0..count {
        let mod_len = read_u32_leb128(data, off)? as usize;
        let mod_name = String::from_utf8_lossy(&data[*off..*off + mod_len]).to_string();
        *off += mod_len;
        let field_len = read_u32_leb128(data, off)? as usize;
        let field_name = String::from_utf8_lossy(&data[*off..*off + field_len]).to_string();
        *off += field_len;
        let kind = data[*off];
        *off += 1;
        let type_idx = read_u32_leb128(data, off)?;
        if kind == 0 { m.imports.push((mod_name, field_name, type_idx)); }
    }
    Ok(())
}

fn parse_funcs(data: &[u8], off: &mut usize, m: &mut ParsedModule) -> Result<(), String> {
    let count = read_u32_leb128(data, off)? as usize;
    for _ in 0..count { m.func_types.push(read_u32_leb128(data, off)?); }
    Ok(())
}

fn parse_exports(data: &[u8], off: &mut usize, m: &mut ParsedModule) -> Result<(), String> {
    let count = read_u32_leb128(data, off)? as usize;
    for _ in 0..count {
        let name_len = read_u32_leb128(data, off)? as usize;
        let name = String::from_utf8_lossy(&data[*off..*off + name_len]).to_string();
        *off += name_len;
        let kind = data[*off];
        *off += 1;
        let idx = read_u32_leb128(data, off)?;
        m.exports.push((name, kind, idx));
    }
    Ok(())
}

fn parse_code(data: &[u8], off: &mut usize, m: &mut ParsedModule) -> Result<(), String> {
    let count = read_u32_leb128(data, off)? as usize;
    for _ in 0..count {
        let body_len = read_u32_leb128(data, off)? as usize;
        let body = data[*off..*off + body_len].to_vec();
        *off += body_len;
        m.code_bodies.push(body);
    }
    Ok(())
}

fn parse_data(data: &[u8], off: &mut usize, m: &mut ParsedModule) -> Result<(), String> {
    let count = read_u32_leb128(data, off)? as usize;
    for _ in 0..count {
        let _idx = read_u32_leb128(data, off)?;
        if data[*off] == 0x41 { *off += 1; }
        let mem_off = read_i32_leb128(data, off)? as u32;
        if data[*off] == 0x0B { *off += 1; }
        let len = read_u32_leb128(data, off)? as usize;
        let seg_data = data[*off..*off + len].to_vec();
        *off += len;
        m.data_segments.push((mem_off, seg_data));
    }
    Ok(())
}
