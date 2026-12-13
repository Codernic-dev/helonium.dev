// SPDX-License-Identifier: Apache-2.0

use crate::ir::IrModule;

pub fn attach_pe_debug_symbols(raw_pe: &[u8], ir: &IrModule) -> Vec<u8> {
    if raw_pe.len() < 256 {
        return raw_pe.to_vec();
    }
    let mut out = raw_pe.to_vec();
    let sym_table_pos = out.len() as u32;
    let num_syms = ir.funcs.len() as u32;

    let mut strtab = vec![0u8; 4];
    for f in &ir.funcs {
        let name_bytes = f.name.as_bytes();
        let mut sym_rec = [0u8; 18];
        if name_bytes.len() <= 8 {
            sym_rec[..name_bytes.len()].copy_from_slice(name_bytes);
        } else {
            let str_off = strtab.len() as u32;
            sym_rec[4..8].copy_from_slice(&str_off.to_le_bytes());
            strtab.extend_from_slice(name_bytes);
            strtab.push(0);
        }
        sym_rec[16] = 2; // C_EXT (storage class)
        sym_rec[17] = 0; // num aux
        out.extend_from_slice(&sym_rec);
    }
    let strtab_len = strtab.len() as u32;
    strtab[0..4].copy_from_slice(&strtab_len.to_le_bytes());
    out.extend_from_slice(&strtab);

    let pe_sig_off = u32::from_le_bytes([raw_pe[0x3c], raw_pe[0x3d], raw_pe[0x3e], raw_pe[0x3f]]) as usize;
    if pe_sig_off + 24 <= out.len() {
        let coff_hdr = pe_sig_off + 4;
        out[coff_hdr + 8..coff_hdr + 12].copy_from_slice(&sym_table_pos.to_le_bytes());
        out[coff_hdr + 12..coff_hdr + 16].copy_from_slice(&num_syms.to_le_bytes());
    }
    out
}

struct MachoPatchCtx<'a> {
    dwarf_cmd: &'a [u8],
    new_text_fsz: u64,
    link_vm: u64,
    link_foff: u64,
    link_fsz: u64,
    sym_rel: u32,
    str_rel: u32,
    str_sz: u32,
    nsyms: u32,
    sig_off: u32,
    sig_len: u32,
}

fn rewrite_macho_cmds(cmds: Vec<Vec<u8>>, p: &MachoPatchCtx<'_>) -> Vec<Vec<u8>> {
    use super::macho_dwarf::*;
    let mut out = Vec::with_capacity(cmds.len() + 1);
    for mut cmd in cmds {
        let c = rd_u32(&cmd, 0);
        if c == 0x19 && cmd[8..24].starts_with(b"__TEXT") {
            wr_u64(&mut cmd, 32, p.new_text_fsz); wr_u64(&mut cmd, 48, p.new_text_fsz);
            if cmd.len() >= 152 {
                let a = rd_u64(&cmd, 104); wr_u64(&mut cmd, 104, a + PAGE_DELTA);
                let o = rd_u32(&cmd, 120); wr_u32(&mut cmd, 120, o + PAGE_DELTA as u32);
            }
        } else if c == 0x19 && cmd[8..24].starts_with(b"__DATA") {
            let a = rd_u64(&cmd, 24); wr_u64(&mut cmd, 24, a + PAGE_DELTA);
        } else if c == 0x19 && cmd[8..24].starts_with(b"__LINKEDIT") {
            out.push(p.dwarf_cmd.to_vec());
            wr_u64(&mut cmd, 24, p.link_vm); wr_u64(&mut cmd, 32, align16k(p.link_fsz as usize) as u64);
            wr_u64(&mut cmd, 40, p.link_foff); wr_u64(&mut cmd, 48, p.link_fsz);
        } else if c == 0x8000_0034 { wr_u32(&mut cmd, 8, p.link_foff as u32); }
        else if c == 0x02 {
            wr_u32(&mut cmd, 8, p.link_foff as u32 + p.sym_rel); wr_u32(&mut cmd, 12, p.nsyms);
            wr_u32(&mut cmd, 16, p.link_foff as u32 + p.str_rel); wr_u32(&mut cmd, 20, p.str_sz);
        } else if c == 0x0b && cmd.len() >= 28 {
            wr_u32(&mut cmd, 20, p.nsyms); wr_u32(&mut cmd, 24, p.nsyms);
        } else if c == 0x8000_0028 { let e = rd_u64(&cmd, 8); wr_u64(&mut cmd, 8, e + PAGE_DELTA); }
        else if c == 0x1d { wr_u32(&mut cmd, 8, p.sig_off); wr_u32(&mut cmd, 12, p.sig_len); }
        out.push(cmd);
    }
    out
}

pub fn attach_macho_debug_symbols_with_ranges(
    raw_macho: &[u8],
    ir: &IrModule,
    code_voff: usize,
    func_ranges: &[(u32, u32)],
) -> Vec<u8> {
    use super::macho_dwarf::*;
    let Some((cmds, lay)) = parse_macho_cmds(raw_macho) else { return raw_macho.to_vec(); };
    let syms = super::dwarf_info::collect_debug_symbols_with_ranges(ir, code_voff, func_ranges);
    let shifted: Vec<super::DebugFnSymbol> = syms.iter().map(|s| super::DebugFnSymbol {
        name: s.name.clone(), offset: s.offset + PAGE_DELTA as u32,
        size: s.size, file: s.file.clone(), line: s.line,
    }).collect();
    let new_text_fsz = lay.old_text_fsz + PAGE_DELTA as usize;
    let dwarf = super::dwarf_info::build_dwarf4_sections(&shifted, TEXT_VMADDR);
    let dwarf_vm = lay.data_end_vm + PAGE_DELTA;
    let (dwarf_cmd, dwarf_raw) = build_dwarf_seg_cmd(dwarf_vm, new_text_fsz, &dwarf);
    let (link_foff, link_vm) = (new_text_fsz + dwarf_raw.len(), dwarf_vm + dwarf_raw.len() as u64);
    let (link_pre, sym_rel, str_rel, str_sz) = build_symtab_payload(&shifted, lay.chained);
    let sig_off = link_foff + link_pre.len();
    let sig_len = 20 + 100 + sig_off.div_ceil(4096) * 32;
    let ctx = MachoPatchCtx {
        dwarf_cmd: &dwarf_cmd, new_text_fsz: new_text_fsz as u64, link_vm, link_foff: link_foff as u64,
        link_fsz: (link_pre.len() + sig_len) as u64, sym_rel: sym_rel as u32, str_rel: str_rel as u32,
        str_sz, nsyms: shifted.len() as u32, sig_off: sig_off as u32, sig_len: sig_len as u32,
    };
    let out_cmds = rewrite_macho_cmds(cmds, &ctx);
    let cmds_bytes: usize = out_cmds.iter().map(|c| c.len()).sum();
    let mut bin = raw_macho[0..32].to_vec();
    wr_u32(&mut bin, 16, out_cmds.len() as u32); wr_u32(&mut bin, 20, cmds_bytes as u32);
    for cmd in out_cmds { bin.extend_from_slice(&cmd); }
    bin.resize(lay.text_sect_off + PAGE_DELTA as usize, 0);
    bin.extend_from_slice(&raw_macho[lay.text_sect_off..lay.old_text_fsz]);
    bin.extend_from_slice(&dwarf_raw);
    bin.extend_from_slice(&link_pre);
    append_macho_codesig(&mut bin, new_text_fsz as u64);
    bin
}

pub fn attach_macho_debug_symbols(raw_macho: &[u8], ir: &IrModule) -> Vec<u8> {
    attach_macho_debug_symbols_with_ranges(raw_macho, ir, crate::codegen::macho::CODE_OFFSET, &[])
}
