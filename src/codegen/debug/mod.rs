// SPDX-License-Identifier: Apache-2.0

pub mod dwarf_info;
pub mod dwarf_line;
pub mod elf_debug;
pub mod macho_dwarf;
pub mod macho_pe_syms;

pub use elf_debug::{attach_elf_debug_symbols, attach_elf_debug_symbols_with_ranges};
pub use macho_pe_syms::{
    attach_macho_debug_symbols, attach_macho_debug_symbols_with_ranges, attach_pe_debug_symbols,
};

#[derive(Clone, Debug)]
pub struct DebugFnSymbol {
    pub name: String,
    pub offset: u32,
    pub size: u32,
    pub file: String,
    pub line: u32,
}
