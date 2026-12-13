// SPDX-License-Identifier: Apache-2.0

use crate::codegen::{arm64, x86_64};
use crate::ir::IrModule;

const EHDR_SIZE: usize = 64;
const PHDR_SIZE: usize = 56;
const SO_CODE_OFF: usize = 256; // 64 + 3*56 = 232, padded to 256

fn elf_sysv_hash(name: &[u8]) -> u32 {
    let mut h = 0u32;
    for &b in name {
        h = (h << 4).wrapping_add(b as u32);
        let g = h & 0xf000_0000;
        if g != 0 {
            h ^= g >> 24;
        }
        h &= !g;
    }
    h
}

fn push_ehdr_dyn(out: &mut Vec<u8>, e_machine: u16) {
    out.extend_from_slice(&[0x7f, b'E', b'L', b'F', 2, 1, 1, 0, 0, 0, 0, 0, 0, 0, 0, 0]);
    out.extend_from_slice(&3u16.to_le_bytes()); // ET_DYN
    out.extend_from_slice(&e_machine.to_le_bytes());
    out.extend_from_slice(&1u32.to_le_bytes());
    out.extend_from_slice(&(SO_CODE_OFF as u64).to_le_bytes());
    out.extend_from_slice(&(EHDR_SIZE as u64).to_le_bytes());
    out.extend_from_slice(&0u64.to_le_bytes());
    out.extend_from_slice(&0u32.to_le_bytes());
    out.extend_from_slice(&(EHDR_SIZE as u16).to_le_bytes());
    out.extend_from_slice(&(PHDR_SIZE as u16).to_le_bytes());
    out.extend_from_slice(&3u16.to_le_bytes());
    out.extend_from_slice(&[0u8; 6]);
}

#[allow(clippy::too_many_arguments)]
fn push_phdr(
    out: &mut Vec<u8>, p_type: u32, p_flags: u32, off: u64, vaddr: u64, filesz: u64, memsz: u64, align: u64,
) {
    out.extend_from_slice(&p_type.to_le_bytes());
    out.extend_from_slice(&p_flags.to_le_bytes());
    out.extend_from_slice(&off.to_le_bytes());
    out.extend_from_slice(&vaddr.to_le_bytes());
    out.extend_from_slice(&vaddr.to_le_bytes());
    out.extend_from_slice(&filesz.to_le_bytes());
    out.extend_from_slice(&memsz.to_le_bytes());
    out.extend_from_slice(&align.to_le_bytes());
}

fn build_dyn_tables(exports: &[(String, u64, u64)], base_off: usize) -> (Vec<u8>, usize, usize, usize, usize) {
    let mut dynstr = vec![0u8];
    let mut dynsym = vec![0u8; 24]; // STN_UNDEF
    let nsyms = exports.len() + 1;
    let nbuckets = nsyms.max(1);
    let mut buckets = vec![0u32; nbuckets];
    let mut chains = vec![0u32; nsyms];
    for (idx, (name, vaddr, size)) in exports.iter().enumerate() {
        let sym_idx = idx + 1;
        let str_off = dynstr.len() as u32;
        dynstr.extend_from_slice(name.as_bytes());
        dynstr.push(0);
        dynsym.extend_from_slice(&str_off.to_le_bytes());
        dynsym.push(0x12); // STB_GLOBAL | STT_FUNC
        dynsym.push(0);
        dynsym.extend_from_slice(&1u16.to_le_bytes()); // shndx = 1
        dynsym.extend_from_slice(&vaddr.to_le_bytes());
        dynsym.extend_from_slice(&size.to_le_bytes());
        let b = (elf_sysv_hash(name.as_bytes()) as usize) % nbuckets;
        chains[sym_idx] = buckets[b];
        buckets[b] = sym_idx as u32;
    }
    let mut tbl = Vec::new();
    let str_off = base_off;
    tbl.extend_from_slice(&dynstr);
    while !tbl.len().is_multiple_of(8) { tbl.push(0); }
    let sym_off = base_off + tbl.len();
    tbl.extend_from_slice(&dynsym);
    let hash_off = base_off + tbl.len();
    tbl.extend_from_slice(&(nbuckets as u32).to_le_bytes());
    tbl.extend_from_slice(&(nsyms as u32).to_le_bytes());
    for b in buckets { tbl.extend_from_slice(&b.to_le_bytes()); }
    for c in chains { tbl.extend_from_slice(&c.to_le_bytes()); }
    while !tbl.len().is_multiple_of(8) { tbl.push(0); }
    let dyn_off = base_off + tbl.len();
    push_dyn_entries(&mut tbl, str_off as u64, dynstr.len() as u64, sym_off as u64, hash_off as u64);
    let dyn_len = base_off + tbl.len() - dyn_off;
    (tbl, dyn_off, dyn_len, sym_off, hash_off)
}

fn push_dyn_entries(tbl: &mut Vec<u8>, strtab: u64, strsz: u64, symtab: u64, hash: u64) {
    let pairs = [
        (4u64, hash),      // DT_HASH
        (5u64, strtab),    // DT_STRTAB
        (6u64, symtab),    // DT_SYMTAB
        (10u64, strsz),    // DT_STRSZ
        (11u64, 24u64),    // DT_SYMENT
        (0u64, 0u64),      // DT_NULL
    ];
    for (tag, val) in pairs {
        tbl.extend_from_slice(&tag.to_le_bytes());
        tbl.extend_from_slice(&val.to_le_bytes());
    }
}

pub fn emit_elf64_shared_lib(ir: &IrModule, is_arm64: bool) -> Result<Vec<u8>, String> {
    if ir.funcs.is_empty() {
        return Err("cannot emit shared library: no exported or reachable functions".into());
    }
    let (mut code, ranges) = if is_arm64 {
        arm64::compile_module_with_debug(ir, arm64::OsAbi::Linux, SO_CODE_OFF as u64)
    } else {
        x86_64::compile_module_with_debug(ir, x86_64::OsAbi::Linux, SO_CODE_OFF as u64, 0)
    };
    let mut exports = Vec::new();
    for (i, f) in ir.funcs.iter().enumerate() {
        if f.is_main || f.name.starts_with('_') || f.name.contains("::") { continue; }
        let (start, len) = ranges.get(i).copied().unwrap_or((0, 0));
        let off = if is_arm64 { start as usize } else { super::append_sysv_x64_adapter(&mut code, start as usize) };
        exports.push((f.name.clone(), (SO_CODE_OFF + off) as u64, len.max(17) as u64));
    }
    let mut tbl_off = SO_CODE_OFF + code.len();
    while !tbl_off.is_multiple_of(16) { tbl_off += 1; }
    let (tbl, dyn_off, dyn_len, _, _) = build_dyn_tables(&exports, tbl_off);
    let total = tbl_off + tbl.len();
    let e_machine = if is_arm64 { 183 } else { 62 };
    let mut out = Vec::with_capacity(total);
    push_ehdr_dyn(&mut out, e_machine);
    push_phdr(&mut out, 1, 7, 0, 0, total as u64, (total + 0x10000) as u64, 0x10000);
    push_phdr(&mut out, 2, 6, dyn_off as u64, dyn_off as u64, dyn_len as u64, dyn_len as u64, 8);
    push_phdr(&mut out, 0x6474_e551, 6, 0, 0, 0, 0, 16);
    out.resize(SO_CODE_OFF, 0);
    out.extend_from_slice(&code);
    out.resize(tbl_off, 0);
    out.extend_from_slice(&tbl);
    Ok(out)
}
