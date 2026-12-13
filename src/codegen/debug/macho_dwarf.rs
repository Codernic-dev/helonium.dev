// SPDX-License-Identifier: Apache-2.0

use super::dwarf_info::DwarfSections;
use super::DebugFnSymbol;
use crate::rt::crypto::sha256_hmac::sha256_bytes;

pub const PAGE_DELTA: u64 = 0x4000;
pub const TEXT_VMADDR: u64 = 0x1_0000_0000;

pub fn rd_u32(b: &[u8], off: usize) -> u32 { u32::from_le_bytes([b[off], b[off + 1], b[off + 2], b[off + 3]]) }
pub fn rd_u64(b: &[u8], off: usize) -> u64 {
    u64::from_le_bytes([b[off], b[off + 1], b[off + 2], b[off + 3], b[off + 4], b[off + 5], b[off + 6], b[off + 7]])
}
pub fn wr_u32(b: &mut [u8], off: usize, v: u32) { b[off..off + 4].copy_from_slice(&v.to_le_bytes()); }
pub fn wr_u64(b: &mut [u8], off: usize, v: u64) { b[off..off + 8].copy_from_slice(&v.to_le_bytes()); }
pub fn align16k(n: usize) -> usize { (n + 0x3fff) & !0x3fff }

fn fixed16(s: &str) -> [u8; 16] {
    let mut b = [0u8; 16];
    let n = s.len().min(16);
    b[..n].copy_from_slice(&s.as_bytes()[..n]);
    b
}

pub fn build_dwarf_seg_cmd(vm: u64, foff: usize, dwarf: &DwarfSections) -> (Vec<u8>, Vec<u8>) {
    let mut raw = Vec::new();
    let specs = [
        ("__debug_abbrev", dwarf.abbrev.as_slice()),
        ("__debug_info", dwarf.info.as_slice()),
        ("__debug_line", dwarf.line.as_slice()),
        ("__debug_str", dwarf.str_tab.as_slice()),
    ];
    let mut sects = Vec::with_capacity(4 * 80);
    for (name, data) in specs {
        let off_in = raw.len();
        raw.extend_from_slice(data);
        sects.extend_from_slice(&fixed16(name));
        sects.extend_from_slice(&fixed16("__DWARF"));
        sects.extend_from_slice(&(vm + off_in as u64).to_le_bytes());
        sects.extend_from_slice(&(data.len() as u64).to_le_bytes());
        sects.extend_from_slice(&((foff + off_in) as u32).to_le_bytes());
        sects.extend_from_slice(&[0u8; 12]);
        sects.extend_from_slice(&0x0200_0000u32.to_le_bytes());
        sects.extend_from_slice(&[0u8; 12]);
    }
    let fsz = align16k(raw.len());
    raw.resize(fsz, 0);
    let mut cmd = Vec::with_capacity(72 + sects.len());
    cmd.extend_from_slice(&0x19u32.to_le_bytes());
    cmd.extend_from_slice(&((72 + 4 * 80) as u32).to_le_bytes());
    cmd.extend_from_slice(&fixed16("__DWARF"));
    cmd.extend_from_slice(&vm.to_le_bytes());
    cmd.extend_from_slice(&(fsz as u64).to_le_bytes());
    cmd.extend_from_slice(&(foff as u64).to_le_bytes());
    cmd.extend_from_slice(&(fsz as u64).to_le_bytes());
    cmd.extend_from_slice(&[1, 0, 0, 0, 1, 0, 0, 0, 4, 0, 0, 0, 0, 0, 0, 0]);
    cmd.extend_from_slice(&sects);
    (cmd, raw)
}

pub fn build_symtab_payload(shifted_syms: &[DebugFnSymbol], mut out: Vec<u8>) -> (Vec<u8>, usize, usize, u32) {
    while !out.len().is_multiple_of(8) { out.push(0); }
    let sym_off_rel = out.len();
    let mut strtab = vec![0u8];
    for s in shifted_syms {
        let name = if s.name == "main" { "_main".to_string() } else { format!("_{}", s.name) };
        let strx = strtab.len() as u32;
        strtab.extend_from_slice(name.as_bytes());
        strtab.push(0);
        out.extend_from_slice(&strx.to_le_bytes());
        out.push(0x0f);
        out.push(1);
        out.extend_from_slice(&0u16.to_le_bytes());
        out.extend_from_slice(&(TEXT_VMADDR + s.offset as u64).to_le_bytes());
    }
    while !out.len().is_multiple_of(8) { out.push(0); }
    let str_off_rel = out.len();
    while !strtab.len().is_multiple_of(8) { strtab.push(0); }
    let str_sz = strtab.len() as u32;
    out.extend_from_slice(&strtab);
    while !out.len().is_multiple_of(16) { out.push(0); }
    (out, sym_off_rel, str_off_rel, str_sz)
}

pub fn append_macho_codesig(bin: &mut Vec<u8>, text_fsz: u64) {
    let sig_off = bin.len();
    let n_pages = sig_off.div_ceil(4096);
    let cd_len = 100 + n_pages * 32;
    let sig_len = 20 + cd_len;
    let mut hdr = Vec::with_capacity(120);
    hdr.extend_from_slice(&0xfade_0cc0u32.to_be_bytes());
    hdr.extend_from_slice(&(sig_len as u32).to_be_bytes());
    hdr.extend_from_slice(&1u32.to_be_bytes());
    hdr.extend_from_slice(&0u32.to_be_bytes());
    hdr.extend_from_slice(&20u32.to_be_bytes());
    hdr.extend_from_slice(&0xfade_0c02u32.to_be_bytes());
    hdr.extend_from_slice(&(cd_len as u32).to_be_bytes());
    hdr.extend_from_slice(&0x0002_0400u32.to_be_bytes());
    hdr.extend_from_slice(&0x0002_0002u32.to_be_bytes());
    hdr.extend_from_slice(&100u32.to_be_bytes());
    hdr.extend_from_slice(&88u32.to_be_bytes());
    hdr.extend_from_slice(&0u32.to_be_bytes());
    hdr.extend_from_slice(&(n_pages as u32).to_be_bytes());
    hdr.extend_from_slice(&(sig_off as u32).to_be_bytes());
    hdr.extend_from_slice(&[32, 2, 0, 12]);
    hdr.extend_from_slice(&[0u8; 24]);
    hdr.extend_from_slice(&0u64.to_be_bytes());
    hdr.extend_from_slice(&text_fsz.to_be_bytes());
    hdr.extend_from_slice(&1u64.to_be_bytes());
    hdr.extend_from_slice(b"helo_bin\0\0\0\0");
    let mut hashes = Vec::with_capacity(n_pages * 32);
    for pg in 0..n_pages {
        let start = pg * 4096;
        hashes.extend_from_slice(&sha256_bytes(&bin[start..(start + 4096).min(sig_off)]));
    }
    bin.extend_from_slice(&hdr);
    bin.extend_from_slice(&hashes);
}

pub struct MachoLayout {
    pub text_sect_off: usize,
    pub old_text_fsz: usize,
    pub data_end_vm: u64,
    pub chained: Vec<u8>,
}

pub fn parse_macho_cmds(raw: &[u8]) -> Option<(Vec<Vec<u8>>, MachoLayout)> {
    if raw.len() < 32 || rd_u32(raw, 0) != 0xfeed_facf { return None; }
    let ncmds = rd_u32(raw, 16) as usize;
    let mut pos = 32usize;
    let mut cmds = Vec::with_capacity(ncmds);
    let (mut text_sect_off, mut old_text_fsz) = (0x400usize, 0x4000usize);
    let mut data_end_vm = TEXT_VMADDR + 0x4000;
    let mut chained = Vec::new();
    for _ in 0..ncmds {
        if pos + 8 > raw.len() { return None; }
        let (c, sz) = (rd_u32(raw, pos), rd_u32(raw, pos + 4) as usize);
        if sz < 8 || pos + sz > raw.len() { return None; }
        let slice = raw[pos..pos + sz].to_vec();
        if c == 0x19 && sz >= 72 {
            let name = &slice[8..24];
            if name.starts_with(b"__TEXT") {
                old_text_fsz = rd_u64(&slice, 48) as usize;
                data_end_vm = TEXT_VMADDR + rd_u64(&slice, 32);
                if sz >= 152 { text_sect_off = rd_u32(&slice, 72 + 48) as usize; }
            } else if name.starts_with(b"__DATA") {
                data_end_vm = rd_u64(&slice, 24) + rd_u64(&slice, 32);
            }
        } else if c == 0x8000_0034 && sz >= 16 {
            let (doff, dsz) = (rd_u32(&slice, 8) as usize, rd_u32(&slice, 12) as usize);
            if doff + dsz <= raw.len() { chained = raw[doff..doff + dsz].to_vec(); }
        }
        cmds.push(slice);
        pos += sz;
    }
    Some((cmds, MachoLayout { text_sect_off, old_text_fsz, data_end_vm, chained }))
}
