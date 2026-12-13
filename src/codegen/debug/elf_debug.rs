// SPDX-License-Identifier: Apache-2.0

use super::dwarf_line::emit_dwarf4_debug_line;
use super::DebugFnSymbol;
use crate::codegen::elf::{BASE_VADDR, CODE_OFFSET};
use crate::ir::IrModule;

pub fn collect_debug_symbols(ir: &IrModule, entry_off: usize) -> Vec<DebugFnSymbol> {
    let mut symbols = Vec::with_capacity(ir.funcs.len());
    let mut cur_off = (CODE_OFFSET + entry_off) as u32;
    for (i, f) in ir.funcs.iter().enumerate() {
        let est_size = (f.insts.len().max(4) * 8) as u32;
        symbols.push(DebugFnSymbol {
            name: f.name.clone(),
            offset: cur_off,
            size: est_size,
            file: "main.hl".to_string(),
            line: (i as u32 + 1) * 10,
        });
        cur_off += est_size;
    }
    symbols
}

fn emit_symtab_and_strtab(symbols: &[DebugFnSymbol]) -> (Vec<u8>, Vec<u8>) {
    let mut strtab = vec![0u8];
    let mut symtab = vec![0u8; 24]; // entry 0 is NULL
    for sym in symbols {
        let name_off = strtab.len() as u32;
        strtab.extend_from_slice(sym.name.as_bytes());
        strtab.push(0);

        symtab.extend_from_slice(&name_off.to_le_bytes()); // st_name
        symtab.push(0x12); // STB_GLOBAL (1) | STT_FUNC (2)
        symtab.push(0); // st_other
        symtab.extend_from_slice(&1u16.to_le_bytes()); // st_shndx = 1 (.text)
        symtab.extend_from_slice(&(BASE_VADDR + sym.offset as u64).to_le_bytes()); // st_value
        symtab.extend_from_slice(&(sym.size as u64).to_le_bytes()); // st_size
    }
    (symtab, strtab)
}

fn emit_shdr_entry(
    sh_name: u32,
    sh_type: u32,
    sh_flags: u64,
    sh_addr: u64,
    sh_offset: u64,
    sh_size: u64,
    sh_link: u32,
    sh_info: u32,
    sh_entsize: u64,
    out: &mut Vec<u8>,
) {
    out.extend_from_slice(&sh_name.to_le_bytes());
    out.extend_from_slice(&sh_type.to_le_bytes());
    out.extend_from_slice(&sh_flags.to_le_bytes());
    out.extend_from_slice(&sh_addr.to_le_bytes());
    out.extend_from_slice(&sh_offset.to_le_bytes());
    out.extend_from_slice(&sh_size.to_le_bytes());
    out.extend_from_slice(&sh_link.to_le_bytes());
    out.extend_from_slice(&sh_info.to_le_bytes());
    out.extend_from_slice(&16u64.to_le_bytes()); // sh_addralign
    out.extend_from_slice(&sh_entsize.to_le_bytes());
}

fn build_shdrs(
    text_size: usize,
    dl_off: usize, dl_size: usize,
    sym_off: usize, sym_size: usize,
    str_off: usize, str_size: usize,
    shstr_off: usize, shstr_size: usize,
) -> Vec<u8> {
    let mut shdrs = Vec::with_capacity(6 * 64);
    // 0: NULL
    shdrs.extend_from_slice(&[0u8; 64]);
    // 1: .text (sh_name: 1)
    emit_shdr_entry(1, 1, 6, BASE_VADDR + CODE_OFFSET as u64, CODE_OFFSET as u64, text_size as u64, 0, 0, 0, &mut shdrs);
    // 2: .debug_line (sh_name: 7)
    emit_shdr_entry(7, 1, 0, 0, dl_off as u64, dl_size as u64, 0, 0, 0, &mut shdrs);
    // 3: .symtab (sh_name: 19)
    emit_shdr_entry(19, 2, 0, 0, sym_off as u64, sym_size as u64, 4, 1, 24, &mut shdrs);
    // 4: .strtab (sh_name: 27)
    emit_shdr_entry(27, 3, 0, 0, str_off as u64, str_size as u64, 0, 0, 0, &mut shdrs);
    // 5: .shstrtab (sh_name: 35)
    emit_shdr_entry(35, 3, 0, 0, shstr_off as u64, shstr_size as u64, 0, 0, 0, &mut shdrs);
    shdrs
}

fn append_elf_dwarf9(
    out: &mut Vec<u8>,
    raw_len: usize,
    syms: &[DebugFnSymbol],
    dwarf: &super::dwarf_info::DwarfSections,
) {
    let (symtab, strtab) = emit_symtab_and_strtab(syms);
    let _ = emit_dwarf4_debug_line(syms, BASE_VADDR);
    let shstrtab = b"\0.text\0.debug_line\0.symtab\0.strtab\0.shstrtab\0.debug_abbrev\0.debug_info\0.debug_str\0";
    let (dl_off, _) = (out.len(), out.extend_from_slice(&dwarf.line));
    let (sym_off, _) = (out.len(), out.extend_from_slice(&symtab));
    let (str_off, _) = (out.len(), out.extend_from_slice(&strtab));
    let (shstr_off, _) = (out.len(), out.extend_from_slice(shstrtab));
    let (da_off, _) = (out.len(), out.extend_from_slice(&dwarf.abbrev));
    let (di_off, _) = (out.len(), out.extend_from_slice(&dwarf.info));
    let (ds_off, _) = (out.len(), out.extend_from_slice(&dwarf.str_tab));
    let e_shoff = out.len();
    let mut shdrs = build_shdrs(
        raw_len.saturating_sub(CODE_OFFSET), dl_off, dwarf.line.len(), sym_off, symtab.len(),
        str_off, strtab.len(), shstr_off, shstrtab.len(),
    );
    emit_shdr_entry(45, 1, 0, 0, da_off as u64, dwarf.abbrev.len() as u64, 0, 0, 0, &mut shdrs);
    emit_shdr_entry(59, 1, 0, 0, di_off as u64, dwarf.info.len() as u64, 0, 0, 0, &mut shdrs);
    emit_shdr_entry(71, 1, 0x30, 0, ds_off as u64, dwarf.str_tab.len() as u64, 0, 0, 1, &mut shdrs);
    out.extend_from_slice(&shdrs);
    out[40..48].copy_from_slice(&(e_shoff as u64).to_le_bytes());
    out[58..60].copy_from_slice(&64u16.to_le_bytes());
    out[60..62].copy_from_slice(&9u16.to_le_bytes());
    out[62..64].copy_from_slice(&5u16.to_le_bytes());
}

pub fn attach_elf_debug_symbols_with_ranges(
    raw_elf: &[u8],
    ir: &IrModule,
    code_voff: usize,
    func_ranges: &[(u32, u32)],
) -> Vec<u8> {
    let symbols = if func_ranges.is_empty() {
        collect_debug_symbols(ir, code_voff.saturating_sub(CODE_OFFSET))
    } else {
        super::dwarf_info::collect_debug_symbols_with_ranges(ir, code_voff, func_ranges)
    };
    let dwarf = super::dwarf_info::build_dwarf4_sections(&symbols, BASE_VADDR);
    let mut out = raw_elf.to_vec();
    append_elf_dwarf9(&mut out, raw_elf.len(), &symbols, &dwarf);
    out
}

pub fn attach_elf_debug_symbols(raw_elf: &[u8], ir: &IrModule, entry_off: usize) -> Vec<u8> {
    attach_elf_debug_symbols_with_ranges(raw_elf, ir, CODE_OFFSET + entry_off, &[])
}
