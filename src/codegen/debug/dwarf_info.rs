// SPDX-License-Identifier: Apache-2.0

use super::dwarf_line::emit_dwarf4_debug_line_with_files;
use super::DebugFnSymbol;
use crate::ir::IrModule;

pub struct DwarfSections {
    pub abbrev: Vec<u8>,
    pub info: Vec<u8>,
    pub line: Vec<u8>,
    pub str_tab: Vec<u8>,
}

pub fn collect_debug_symbols_with_ranges(
    ir: &IrModule,
    code_voff: usize,
    func_ranges: &[(u32, u32)],
) -> Vec<DebugFnSymbol> {
    let mut symbols = Vec::with_capacity(ir.funcs.len());
    let mut cur_off = code_voff as u32;
    for (i, f) in ir.funcs.iter().enumerate() {
        let (off, size) = if let Some(&(fn_off, fn_sz)) = func_ranges.get(i) {
            (code_voff as u32 + fn_off, fn_sz.max(4))
        } else {
            let est = (f.insts.len().max(4) * 8) as u32;
            let o = cur_off;
            cur_off += est;
            (o, est)
        };
        let file = if f.src_file.is_empty() { "main.hl".to_string() } else { f.src_file.clone() };
        let name = if f.is_main { "main".to_string() } else if f.name.is_empty() { format!("fn_{i}") } else { f.name.clone() };
        symbols.push(DebugFnSymbol { name, offset: off, size, file, line: f.src_line.max(1) });
    }
    symbols
}

fn push_uleb128(out: &mut Vec<u8>, mut v: u64) {
    loop {
        let mut byte = (v & 0x7f) as u8;
        v >>= 7;
        if v != 0 { byte |= 0x80; }
        out.push(byte);
        if v == 0 { break; }
    }
}

fn push_strp(str_tab: &mut Vec<u8>, s: &str) -> u32 {
    let off = str_tab.len() as u32;
    str_tab.extend_from_slice(s.as_bytes());
    str_tab.push(0);
    off
}

fn collect_unique_files(symbols: &[DebugFnSymbol]) -> Vec<String> {
    let mut files: Vec<String> = Vec::new();
    for s in symbols {
        let f = if s.file.is_empty() { "main.hl" } else { s.file.as_str() };
        if !files.iter().any(|x| x == f) {
            files.push(f.to_string());
        }
    }
    if files.is_empty() {
        files.push("main.hl".to_string());
    }
    files
}

fn emit_debug_abbrev() -> Vec<u8> {
    vec![
        1, 0x11, 1,
        0x25, 0x0e,
        0x13, 0x05,
        0x03, 0x0e,
        0x11, 0x01,
        0x12, 0x06,
        0x10, 0x17,
        0x00, 0x00,
        2, 0x2e, 0,
        0x03, 0x0e,
        0x3a, 0x0b,
        0x3b, 0x0f,
        0x11, 0x01,
        0x12, 0x06,
        0x00, 0x00,
        0,
    ]
}

fn emit_subprogram_die(
    info: &mut Vec<u8>,
    str_tab: &mut Vec<u8>,
    sym: &DebugFnSymbol,
    files: &[String],
    base_vaddr: u64,
) {
    let fidx = files.iter().position(|f| f == &sym.file).map_or(1u8, |p| (p + 1) as u8);
    let name_off = push_strp(str_tab, &sym.name);
    info.push(2);
    info.extend_from_slice(&name_off.to_le_bytes());
    info.push(fidx);
    push_uleb128(info, sym.line.max(1) as u64);
    info.extend_from_slice(&(base_vaddr + sym.offset as u64).to_le_bytes());
    info.extend_from_slice(&sym.size.max(1).to_le_bytes());
}

pub fn build_dwarf4_sections(symbols: &[DebugFnSymbol], text_base_vaddr: u64) -> DwarfSections {
    let filenames = collect_unique_files(symbols);
    let abbrev = emit_debug_abbrev();
    let line = emit_dwarf4_debug_line_with_files(symbols, text_base_vaddr, &filenames);
    let mut str_tab = Vec::new();
    let prod_off = push_strp(&mut str_tab, "Helonium Compiler 1.5");
    let cu_off = push_strp(&mut str_tab, &filenames[0]);

    let min_pc = symbols.iter().map(|s| text_base_vaddr + s.offset as u64).min().unwrap_or(text_base_vaddr);
    let max_pc = symbols.iter().map(|s| text_base_vaddr + s.offset as u64 + s.size.max(1) as u64).max().unwrap_or(min_pc);
    let cu_span = (max_pc.saturating_sub(min_pc)).max(1) as u32;

    let mut info = Vec::with_capacity(symbols.len() * 24 + 64);
    info.extend_from_slice(&0u32.to_le_bytes());
    info.extend_from_slice(&4u16.to_le_bytes());
    info.extend_from_slice(&0u32.to_le_bytes());
    info.push(8);
    info.push(1);
    info.extend_from_slice(&prod_off.to_le_bytes());
    info.extend_from_slice(&0x000cu16.to_le_bytes());
    info.extend_from_slice(&cu_off.to_le_bytes());
    info.extend_from_slice(&min_pc.to_le_bytes());
    info.extend_from_slice(&cu_span.to_le_bytes());
    info.extend_from_slice(&0u32.to_le_bytes());

    for sym in symbols {
        emit_subprogram_die(&mut info, &mut str_tab, sym, &filenames, text_base_vaddr);
    }
    info.push(0);
    let unit_len = (info.len() - 4) as u32;
    info[0..4].copy_from_slice(&unit_len.to_le_bytes());
    DwarfSections { abbrev, info, line, str_tab }
}
