// SPDX-License-Identifier: Apache-2.0

use crate::codegen::macho::headers::{push_segment64, CpuArch};
use crate::codegen::macho::writer::{align_up, push_padded16, push_u32, push_u64};
use crate::codegen::{arm64, x86_64};
use crate::ir::IrModule;

const DYLIB_CODE_OFF: usize = 0x400;

fn push_macho_header(out: &mut Vec<u8>, arch: CpuArch, ncmds: u32, sizeofcmds: u32) {
    let (cputype, cpusub) = match arch {
        CpuArch::Arm64 => (0x0100_000Cu32, 0u32),
        CpuArch::X86_64 => (0x0100_0007u32, 3u32),
    };
    push_u32(out, 0xFEED_FACF);
    push_u32(out, cputype);
    push_u32(out, cpusub);
    push_u32(out, 6); // MH_DYLIB
    push_u32(out, ncmds);
    push_u32(out, sizeofcmds);
    push_u32(out, 0x0010_0085);
    push_u32(out, 0);
}

fn build_symtab_data(exports: &[(String, u64)]) -> (Vec<u8>, Vec<u8>) {
    let mut strtab = vec![0u8];
    let mut nlists = Vec::with_capacity(exports.len() * 16);
    for (name, addr) in exports {
        let str_off = strtab.len() as u32;
        strtab.push(b'_');
        strtab.extend_from_slice(name.as_bytes());
        strtab.push(0);
        push_u32(&mut nlists, str_off);
        nlists.push(0x0f);
        nlists.push(1);
        nlists.extend_from_slice(&0u16.to_le_bytes());
        push_u64(&mut nlists, *addr);
    }
    (nlists, strtab)
}

fn emit_text_sect_cmd(cmds: &mut Vec<u8>, code_len: usize, text_fs: usize) {
    push_u32(cmds, 0x19);
    push_u32(cmds, 152);
    push_padded16(cmds, b"__TEXT");
    push_u64(cmds, 0);
    push_u64(cmds, text_fs as u64);
    push_u64(cmds, 0);
    push_u64(cmds, text_fs as u64);
    push_u32(cmds, 5);
    push_u32(cmds, 5);
    push_u32(cmds, 1);
    push_u32(cmds, 0);
    push_padded16(cmds, b"__text");
    push_padded16(cmds, b"__TEXT");
    push_u64(cmds, DYLIB_CODE_OFF as u64);
    push_u64(cmds, code_len as u64);
    push_u32(cmds, DYLIB_CODE_OFF as u32);
    push_u32(cmds, 4);
    for w in [0u32, 0, 0x8000_0400, 0, 0, 0] {
        push_u32(cmds, w);
    }
}

fn emit_dylib_meta_cmds(cmds: &mut Vec<u8>, text_fs: usize, symoff: usize, nsyms: usize, stroff: usize, strsz: usize) {
    let linkedit_sz = align_up(nsyms * 16 + strsz, 0x4000);
    push_segment64(cmds, b"__LINKEDIT", text_fs as u64, linkedit_sz as u64, text_fs as u64, (nsyms * 16 + strsz) as u64, 1, 1, 0);
    push_u32(cmds, 0x0d);
    push_u32(cmds, 40);
    push_u32(cmds, 24);
    push_u32(cmds, 0);
    push_u32(cmds, 0x0001_0000);
    push_u32(cmds, 0x0001_0000);
    cmds.extend_from_slice(b"libhelo.dylib\0\0\0");
    push_u32(cmds, 0x02);
    push_u32(cmds, 24);
    push_u32(cmds, symoff as u32);
    push_u32(cmds, nsyms as u32);
    push_u32(cmds, stroff as u32);
    push_u32(cmds, strsz as u32);
}

pub fn emit_macho_dylib(ir: &IrModule, arch: CpuArch) -> Result<Vec<u8>, String> {
    let (mut code, ranges) = match arch {
        CpuArch::Arm64 => arm64::compile_module_with_debug(ir, arm64::OsAbi::Macos, DYLIB_CODE_OFF as u64),
        CpuArch::X86_64 => x86_64::compile_module_with_debug(ir, x86_64::OsAbi::Macos, DYLIB_CODE_OFF as u64, 0),
    };
    let mut exports = Vec::new();
    for (i, f) in ir.funcs.iter().enumerate() {
        if f.is_main || f.name.starts_with('_') || f.name.contains("::") { continue; }
        let (start, _) = ranges.get(i).copied().unwrap_or((0, 0));
        let off = if arch == CpuArch::Arm64 { start as usize } else { super::append_sysv_x64_adapter(&mut code, start as usize) };
        exports.push((f.name.clone(), (DYLIB_CODE_OFF + off) as u64));
    }
    let text_fs = align_up(DYLIB_CODE_OFF + code.len(), 0x4000);
    let (nlists, strtab) = build_symtab_data(&exports);
    let symoff = text_fs;
    let stroff = symoff + nlists.len();
    let mut cmds = Vec::new();
    emit_text_sect_cmd(&mut cmds, code.len(), text_fs);
    emit_dylib_meta_cmds(&mut cmds, text_fs, symoff, exports.len(), stroff, strtab.len());
    let mut out = Vec::with_capacity(stroff + strtab.len());
    push_macho_header(&mut out, arch, 4, cmds.len() as u32);
    out.extend_from_slice(&cmds);
    out.resize(DYLIB_CODE_OFF, 0);
    out.extend_from_slice(&code);
    out.resize(text_fs, 0);
    out.extend_from_slice(&nlists);
    out.extend_from_slice(&strtab);
    Ok(out)
}
