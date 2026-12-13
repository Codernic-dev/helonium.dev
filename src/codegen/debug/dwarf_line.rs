// SPDX-License-Identifier: Apache-2.0

use super::DebugFnSymbol;

fn write_dwarf4_header(out: &mut Vec<u8>, filenames: &[String]) {
    out.extend_from_slice(&4u16.to_le_bytes()); // version
    let header_len_pos = out.len();
    out.extend_from_slice(&0u32.to_le_bytes()); // header_length placeholder

    out.push(1); // min_inst_len
    out.push(1); // max_ops_per_inst
    out.push(1); // default_is_stmt
    out.push((-5i8) as u8); // line_base
    out.push(14); // line_range
    out.push(13); // opcode_base
    out.extend_from_slice(&[0, 1, 1, 1, 1, 0, 0, 0, 1, 0, 0, 1]); // opcode lengths

    out.extend_from_slice(b"src\0\0"); // include dirs: "src", terminator

    for f in filenames {
        out.extend_from_slice(f.as_bytes());
        out.push(0);
        out.push(1); // dir index 1
        out.push(0); // time 0
        out.push(0); // len 0
    }
    out.push(0); // end of files

    let header_len = (out.len() - (header_len_pos + 4)) as u32;
    out[header_len_pos..header_len_pos + 4].copy_from_slice(&header_len.to_le_bytes());
}

fn emit_line_program_step(out: &mut Vec<u8>, vaddr: u64, size: u32, line: u32) {
    // DW_LNE_set_address (extended opcode 2, len 9)
    out.extend_from_slice(&[0x00, 0x09, 0x02]);
    out.extend_from_slice(&vaddr.to_le_bytes());

    // DW_LNS_advance_line (opcode 3)
    out.push(0x03);
    let s_line = if line > 0 { line as i32 } else { 1 };
    let mut val = s_line - 1;
    let mut more = true;
    while more {
        let mut byte = (val & 0x7f) as u8;
        val >>= 7;
        if (val == 0 && (byte & 0x40) == 0) || (val == -1 && (byte & 0x40) != 0) {
            more = false;
        } else {
            byte |= 0x80;
        }
        out.push(byte);
    }
    out.push(0x01); // DW_LNS_copy

    if size > 0 {
        out.push(0x02); // DW_LNS_advance_pc
        let mut uval = size;
        loop {
            let mut byte = (uval & 0x7f) as u8;
            uval >>= 7;
            if uval != 0 { byte |= 0x80; }
            out.push(byte);
            if uval == 0 { break; }
        }
        out.push(0x01); // DW_LNS_copy
    }

    out.extend_from_slice(&[0x00, 0x01, 0x01]); // DW_LNE_end_sequence
}

fn write_line_uleb(out: &mut Vec<u8>, mut val: u64) {
    loop {
        let mut b = (val & 0x7f) as u8;
        val >>= 7;
        if val != 0 { b |= 0x80; }
        out.push(b);
        if val == 0 { break; }
    }
}

fn emit_multi_line_seq(out: &mut Vec<u8>, vaddr: u64, size: u32, file_idx: u8, line: u32) {
    out.push(0x04);
    write_line_uleb(out, file_idx as u64);
    out.extend_from_slice(&[0x00, 0x09, 0x02]);
    out.extend_from_slice(&vaddr.to_le_bytes());
    let mut delta = (line as i64) - 1;
    out.push(0x03);
    loop {
        let byte = (delta & 0x7f) as u8;
        delta >>= 7;
        let done = (delta == 0 && (byte & 0x40) == 0) || (delta == -1 && (byte & 0x40) != 0);
        out.push(if done { byte } else { byte | 0x80 });
        if done { break; }
    }
    out.push(0x01);
    let end_addr = vaddr + size.max(1) as u64;
    out.extend_from_slice(&[0x00, 0x09, 0x02]);
    out.extend_from_slice(&end_addr.to_le_bytes());
    out.extend_from_slice(&[0x00, 0x01, 0x01]);
}

pub fn emit_dwarf4_debug_line_with_files(
    symbols: &[DebugFnSymbol],
    base_vaddr: u64,
    filenames: &[String],
) -> Vec<u8> {
    let mut out: Vec<u8> = Vec::with_capacity(symbols.len() * 48 + 128);
    out.extend_from_slice(&0u32.to_le_bytes());
    write_dwarf4_header(&mut out, filenames);
    for sym in symbols {
        let fidx = filenames.iter().position(|f| f == &sym.file).map_or(1u8, |p| (p + 1) as u8);
        emit_multi_line_seq(&mut out, base_vaddr + sym.offset as u64, sym.size, fidx, sym.line.max(1));
    }
    let unit_len = (out.len() - 4) as u32;
    out[0..4].copy_from_slice(&unit_len.to_le_bytes());
    out
}

pub fn emit_dwarf4_debug_line(symbols: &[DebugFnSymbol], base_vaddr: u64) -> Vec<u8> {
    let mut out: Vec<u8> = Vec::with_capacity(symbols.len() * 48 + 128);
    out.extend_from_slice(&0u32.to_le_bytes()); // unit_length placeholder

    let filenames = vec!["main.hl".to_string()];
    write_dwarf4_header(&mut out, &filenames);

    for sym in symbols {
        let vaddr = base_vaddr + sym.offset as u64;
        emit_line_program_step(&mut out, vaddr, sym.size, sym.line);
    }

    let unit_len = (out.len() - 4) as u32;
    out[0..4].copy_from_slice(&unit_len.to_le_bytes());
    out
}
