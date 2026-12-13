// SPDX-License-Identifier: Apache-2.0

use super::headers::{compute_layout, push_segment64, CpuArch, MachoLayout, CODE_OFFSET, TEXT_VMADDR};
use super::sha256::sha256;
use super::writer::{align_up, push_padded16, push_u32, push_u32_be, push_u64, push_u64_be};

fn emit_cmds_pt1(cmds: &mut Vec<u8>, l: &MachoLayout, code_len: usize) {
    push_segment64(cmds, b"__PAGEZERO", 0, TEXT_VMADDR, 0, 0, 0, 0, 0);
    push_u32(cmds, 0x19);
    push_u32(cmds, 152);
    push_padded16(cmds, b"__TEXT");
    push_u64(cmds, TEXT_VMADDR);
    push_u64(cmds, l.text_filesize as u64);
    push_u64(cmds, 0);
    push_u64(cmds, l.text_filesize as u64);
    push_u32(cmds, 5);
    push_u32(cmds, 5);
    push_u32(cmds, 1);
    push_u32(cmds, 0);
    push_padded16(cmds, b"__text");
    push_padded16(cmds, b"__TEXT");
    push_u64(cmds, TEXT_VMADDR + CODE_OFFSET as u64);
    push_u64(cmds, code_len as u64);
    push_u32(cmds, CODE_OFFSET as u32);
    push_u32(cmds, 4);
    push_u32(cmds, 0);
    push_u32(cmds, 0);
    push_u32(cmds, 0x8000_0400);
    push_u32(cmds, 0);
    push_u32(cmds, 0);
    push_u32(cmds, 0);
    if l.data_vmsize > 0 {
        push_segment64(cmds, b"__DATA", TEXT_VMADDR + l.text_filesize as u64, l.data_vmsize as u64, 0, 0, 3, 3, 0);
    }
}

fn emit_cmds_pt2(cmds: &mut Vec<u8>, l: &MachoLayout) {
    let linkedit_filesize = l.superblob_len + (l.sig_off - l.text_filesize);
    let linkedit_vmsize = align_up(linkedit_filesize, 0x4000);
    let linkedit_vmaddr = TEXT_VMADDR + (l.text_filesize + l.data_vmsize) as u64;
    push_segment64(
        cmds, b"__LINKEDIT", linkedit_vmaddr, linkedit_vmsize as u64,
        l.text_filesize as u64, linkedit_filesize as u64, 1, 1, 0,
    );
    push_u32(cmds, 0x8000_0034);
    push_u32(cmds, 16);
    push_u32(cmds, l.text_filesize as u32);
    push_u32(cmds, 56);
    push_u32(cmds, 0x02);
    push_u32(cmds, 24);
    push_u32(cmds, (l.text_filesize + 56) as u32);
    push_u32(cmds, 1);
    push_u32(cmds, (l.text_filesize + 72) as u32);
    push_u32(cmds, 8);
    push_u32(cmds, 0x0b);
    push_u32(cmds, 80);
    for _ in 0..3 { push_u32(cmds, 0); }
    push_u32(cmds, 1);
    push_u32(cmds, 1);
    for _ in 0..13 { push_u32(cmds, 0); }
}

fn emit_cmds_pt3(cmds: &mut Vec<u8>, l: &MachoLayout, entry_off: usize) {
    push_u32(cmds, 0x0e);
    push_u32(cmds, 32);
    push_u32(cmds, 12);
    cmds.extend_from_slice(b"/usr/lib/dyld\0\0\0\0\0\0\0");
    push_u32(cmds, 0x32);
    push_u32(cmds, 24);
    push_u32(cmds, 1);
    push_u32(cmds, 0x000e_0000);
    push_u32(cmds, 0x000f_0000);
    push_u32(cmds, 0);
    push_u32(cmds, 0x8000_0028);
    push_u32(cmds, 24);
    push_u64(cmds, (CODE_OFFSET + entry_off) as u64);
    push_u64(cmds, 0);
    push_u32(cmds, 0x0c);
    push_u32(cmds, 56);
    push_u32(cmds, 24);
    push_u32(cmds, 2);
    push_u32(cmds, 0x0547_0000);
    push_u32(cmds, 0x0001_0000);
    cmds.extend_from_slice(b"/usr/lib/libSystem.B.dylib\0\0\0\0\0\0");
    push_u32(cmds, 0x1d);
    push_u32(cmds, 16);
    push_u32(cmds, l.sig_off as u32);
    push_u32(cmds, l.superblob_len as u32);
}

fn emit_linkedit_data(bin: &mut Vec<u8>, strtab: &[u8]) {
    push_u32(bin, 0);
    push_u32(bin, 32);
    push_u32(bin, 48);
    push_u32(bin, 48);
    push_u32(bin, 0);
    push_u32(bin, 1);
    push_u32(bin, 0);
    push_u32(bin, 0);
    push_u32(bin, 3);
    push_u32(bin, 0);
    push_u32(bin, 0);
    push_u32(bin, 0);
    push_u64(bin, 0);
    push_u32(bin, 1);
    bin.push(0x0f);
    bin.push(1);
    bin.extend_from_slice(&0u16.to_le_bytes());
    push_u64(bin, TEXT_VMADDR + CODE_OFFSET as u64);
    bin.extend_from_slice(strtab);
}

fn emit_codesign_blob(bin: &mut Vec<u8>, l: &MachoLayout, hashes: &[u8]) {
    push_u32_be(bin, 0xfade_0cc0);
    push_u32_be(bin, l.superblob_len as u32);
    push_u32_be(bin, 1);
    push_u32_be(bin, 0);
    push_u32_be(bin, 20);
    let cd_start = bin.len();
    push_u32_be(bin, 0xfade_0c02);
    push_u32_be(bin, l.cd_len as u32);
    push_u32_be(bin, 0x0002_0400);
    push_u32_be(bin, 0x0002_0002);
    push_u32_be(bin, l.hash_offset as u32);
    push_u32_be(bin, 88);
    push_u32_be(bin, 0);
    push_u32_be(bin, l.n_code_slots as u32);
    push_u32_be(bin, l.sig_off as u32);
    bin.push(32);
    bin.push(2);
    bin.push(0);
    bin.push(12);
    push_u32_be(bin, 0);
    push_u32_be(bin, 0);
    push_u32_be(bin, 0);
    push_u32_be(bin, 0);
    push_u64_be(bin, 0);
    push_u64_be(bin, 0);
    push_u64_be(bin, l.text_filesize as u64);
    push_u64_be(bin, 1);
    bin.extend_from_slice(b"helo_bin\0");
    while (bin.len() - cd_start) < l.hash_offset {
        bin.push(0);
    }
    bin.extend_from_slice(hashes);
}

pub fn emit_macho64_with_entry(code_and_rodata: &[u8], arch: CpuArch, entry_off: usize, bss_size: usize) -> Vec<u8> {
    let l = compute_layout(code_and_rodata.len(), bss_size);
    let mut cmds = Vec::with_capacity(720);
    emit_cmds_pt1(&mut cmds, &l, code_and_rodata.len());
    emit_cmds_pt2(&mut cmds, &l);
    emit_cmds_pt3(&mut cmds, &l, entry_off);

    let mut bin = Vec::with_capacity(l.sig_off + l.superblob_len);
    let (cputype, cpusubtype) = match arch {
        CpuArch::Arm64 => (0x0100_000c, 0),
        CpuArch::X86_64 => (0x0100_0007, 3),
    };
    let ncmds = if l.data_vmsize > 0 { 12 } else { 11 };
    push_u32(&mut bin, 0xfeed_facf);
    push_u32(&mut bin, cputype);
    push_u32(&mut bin, cpusubtype);
    push_u32(&mut bin, 2);
    push_u32(&mut bin, ncmds);
    push_u32(&mut bin, cmds.len() as u32);
    push_u32(&mut bin, 0x0020_0085);
    push_u32(&mut bin, 0);
    bin.extend_from_slice(&cmds);
    bin.resize(CODE_OFFSET, 0);
    bin.extend_from_slice(code_and_rodata);
    bin.resize(l.text_filesize, 0);

    emit_linkedit_data(&mut bin, b"\0_main\0\0");
    bin.resize(l.sig_off, 0);

    let mut page_hashes = Vec::with_capacity(l.n_code_slots * 32);
    for page_idx in 0..l.n_code_slots {
        let start = page_idx * 4096;
        let end = (start + 4096).min(l.sig_off);
        page_hashes.extend_from_slice(&sha256(&bin[start..end]));
    }
    emit_codesign_blob(&mut bin, &l, &page_hashes);
    bin
}

pub fn emit_macho64(code_and_rodata: &[u8], arch: CpuArch) -> Vec<u8> {
    emit_macho64_with_entry(code_and_rodata, arch, 0, 0)
}
