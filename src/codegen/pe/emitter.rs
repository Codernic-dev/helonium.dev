// SPDX-License-Identifier: Apache-2.0

use super::writer::{
    align_up, push_hint_name, push_sect_hdr, push_u16, push_u32, push_u64, write_u32, write_u64,
};
use crate::codegen::x86_64::{self, OsAbi};
use crate::ir::IrModule;

pub(crate) const IMAGE_BASE: u64 = 0x0000_0001_4000_0000;
pub(crate) const SECT_ALIGN: usize = 0x1000;
pub(crate) const FILE_ALIGN: usize = 0x200;
pub(crate) const HEADERS_SIZE: usize = 0x200;
pub(crate) const TEXT_RVA: u32 = 0x1000;

fn build_idata(idata_rva: usize) -> (Vec<u8>, usize, usize) {
    let ilt_rva = idata_rva + 0x28;
    let iat_rva = idata_rva + 0x48;
    let mut idata = vec![0u8; 0x68];
    let hn_get_std = idata_rva + idata.len();
    push_hint_name(&mut idata, b"GetStdHandle");
    let hn_write_file = idata_rva + idata.len();
    push_hint_name(&mut idata, b"WriteFile");
    let hn_exit_proc = idata_rva + idata.len();
    push_hint_name(&mut idata, b"ExitProcess");
    let dll_name_rva = idata_rva + idata.len();
    idata.extend_from_slice(b"KERNEL32.dll\0");
    if !idata.len().is_multiple_of(2) {
        idata.push(0);
    }
    write_u32(&mut idata, 0, ilt_rva as u32);
    write_u32(&mut idata, 4, 0);
    write_u32(&mut idata, 8, 0);
    write_u32(&mut idata, 12, dll_name_rva as u32);
    write_u32(&mut idata, 16, iat_rva as u32);
    for base in [0x28usize, 0x48usize] {
        write_u64(&mut idata, base, hn_get_std as u64);
        write_u64(&mut idata, base + 8, hn_write_file as u64);
        write_u64(&mut idata, base + 16, hn_exit_proc as u64);
        write_u64(&mut idata, base + 24, 0);
    }
    (idata, ilt_rva, iat_rva)
}

fn emit_dos_and_coff_headers_n(exe: &mut Vec<u8>, num_sections: u16) {
    exe.extend_from_slice(b"MZ");
    exe.resize(0x3c, 0);
    push_u32(exe, 0x40);
    exe.extend_from_slice(b"PE\0\0");
    push_u16(exe, 0x8664);
    push_u16(exe, num_sections);
    push_u32(exe, 0);
    push_u32(exe, 0);
    push_u32(exe, 0);
    push_u16(exe, 240);
    push_u16(exe, 0x0022);
}

fn emit_optional_header(
    exe: &mut Vec<u8>,
    text_raw_size: usize,
    idata_raw_size: usize,
    size_of_image: usize,
) {
    push_u16(exe, 0x020b);
    exe.push(1);
    exe.push(0);
    push_u32(exe, text_raw_size as u32);
    push_u32(exe, idata_raw_size as u32);
    push_u32(exe, 0);
    push_u32(exe, TEXT_RVA);
    push_u32(exe, TEXT_RVA);
    push_u64(exe, IMAGE_BASE);
    push_u32(exe, SECT_ALIGN as u32);
    push_u32(exe, FILE_ALIGN as u32);
    push_u16(exe, 6);
    push_u16(exe, 0);
    push_u16(exe, 0);
    push_u16(exe, 0);
    push_u16(exe, 6);
    push_u16(exe, 0);
    push_u32(exe, 0);
    push_u32(exe, size_of_image as u32);
    push_u32(exe, HEADERS_SIZE as u32);
    push_u32(exe, 0);
    push_u16(exe, 3);
    push_u16(exe, 0x8140);
    push_u64(exe, 0x0010_0000);
    push_u64(exe, 0x0000_4000);
    push_u64(exe, 0x0010_0000);
    push_u64(exe, 0x0000_1000);
    push_u32(exe, 0);
    push_u32(exe, 16);
}

fn emit_data_dirs(exe: &mut Vec<u8>, idata_rva: usize) {
    for dir_idx in 0..16 {
        match dir_idx {
            1 => {
                push_u32(exe, idata_rva as u32);
                push_u32(exe, 40);
            }
            12 => {
                push_u32(exe, (idata_rva + 0x48) as u32);
                push_u32(exe, 32);
            }
            _ => {
                push_u32(exe, 0);
                push_u32(exe, 0);
            }
        }
    }
}

fn emit_section_headers(
    exe: &mut Vec<u8>,
    text_vsize: usize,
    text_raw: usize,
    idata_vsize: usize,
    idata_rva: usize,
    idata_raw: usize,
) {
    let text_ptr = HEADERS_SIZE;
    let idata_ptr = text_ptr + text_raw;
    push_sect_hdr(
        exe,
        b".text\0\0\0",
        text_vsize as u32,
        TEXT_RVA,
        text_raw as u32,
        text_ptr as u32,
        0x6000_0020,
    );
    push_sect_hdr(
        exe,
        b".idata\0\0",
        idata_vsize as u32,
        idata_rva as u32,
        idata_raw as u32,
        idata_ptr as u32,
        0xc000_0040,
    );
}

pub fn emit_pe64_from_builder<F: Fn(u64) -> Vec<u8>>(bss_rva: usize, build_text: F) -> Vec<u8> {
    let dummy = build_text(IMAGE_BASE + 0x2000);
    let text_virt_size = dummy.len();
    let text_raw_size = align_up(text_virt_size, FILE_ALIGN);
    let idata_rva = TEXT_RVA as usize + align_up(text_virt_size.max(1), SECT_ALIGN);
    let (idata, _ilt_rva, iat_rva) = build_idata(idata_rva);
    let text_bytes = build_text(IMAGE_BASE + iat_rva as u64);
    let idata_virt_size = idata.len();
    let idata_raw_size = align_up(idata_virt_size, FILE_ALIGN);
    let base_img = idata_rva + align_up(idata_virt_size, SECT_ALIGN);
    let size_of_image = base_img.max(bss_rva + 0x10_0000);
    let idata_file_ptr = HEADERS_SIZE + text_raw_size;
    let mut exe = Vec::with_capacity(idata_file_ptr + idata_raw_size);
    emit_dos_and_coff_headers_n(&mut exe, if bss_rva > 0 { 3 } else { 2 });
    emit_optional_header(&mut exe, text_raw_size, idata_raw_size, size_of_image);
    emit_data_dirs(&mut exe, idata_rva);
    emit_section_headers(&mut exe, text_virt_size, text_raw_size, idata_virt_size, idata_rva, idata_raw_size);
    if bss_rva > 0 {
        push_sect_hdr(&mut exe, b".bss\0\0\0\0", 0x10_0000, bss_rva as u32, 0, 0, 0xC000_0080);
    }
    exe.resize(HEADERS_SIZE, 0);
    exe.extend_from_slice(&text_bytes);
    exe.resize(idata_file_ptr, 0);
    exe.extend_from_slice(&idata);
    exe.resize(idata_file_ptr + idata_raw_size, 0);
    exe
}

pub fn emit_pe64(ir: &IrModule) -> Vec<u8> {
    emit_pe64_from_builder(0, |iat_va| {
        x86_64::compile_module(ir, OsAbi::Windows, IMAGE_BASE + TEXT_RVA as u64, iat_va)
    })
}
