// SPDX-License-Identifier: Apache-2.0

use crate::codegen::pe::writer::{align_up, push_sect_hdr, push_u16, push_u32, push_u64, write_u32};
use crate::codegen::x86_64::{self, OsAbi};
use crate::ir::IrModule;

const DLL_IMAGE_BASE: u64 = 0x0000_0001_8000_0000;
const SECT_ALIGN: usize = 0x1000;
const FILE_ALIGN: usize = 0x200;
const HEADERS_SIZE: usize = 0x200;
const TEXT_RVA: u32 = 0x1000;

fn build_edata(edata_rva: usize, exports: &[(String, u32)]) -> Vec<u8> {
    let n = exports.len();
    let mut edata = vec![0u8; 40];
    let addr_tbl_off = 40;
    let name_ptr_off = addr_tbl_off + n * 4;
    let ord_tbl_off = name_ptr_off + n * 4;
    edata.resize(ord_tbl_off + n * 2, 0);
    let dll_name_rva = (edata_rva + edata.len()) as u32;
    edata.extend_from_slice(b"helo.dll\0");
    for (i, (name, fn_rva)) in exports.iter().enumerate() {
        write_u32(&mut edata, addr_tbl_off + i * 4, *fn_rva);
        let nrva = (edata_rva + edata.len()) as u32;
        write_u32(&mut edata, name_ptr_off + i * 4, nrva);
        let ord = (i as u16).to_le_bytes();
        edata[ord_tbl_off + i * 2] = ord[0];
        edata[ord_tbl_off + i * 2 + 1] = ord[1];
        edata.extend_from_slice(name.as_bytes());
        edata.push(0);
    }
    write_u32(&mut edata, 12, dll_name_rva);
    write_u32(&mut edata, 16, 1);
    write_u32(&mut edata, 20, n as u32);
    write_u32(&mut edata, 24, n as u32);
    write_u32(&mut edata, 28, (edata_rva + addr_tbl_off) as u32);
    write_u32(&mut edata, 32, (edata_rva + name_ptr_off) as u32);
    write_u32(&mut edata, 36, (edata_rva + ord_tbl_off) as u32);
    edata
}

fn emit_dll_headers(dll: &mut Vec<u8>, text_raw: usize, edata_raw: usize, edata_rva: usize, edata_len: usize, img_sz: usize) {
    dll.extend_from_slice(b"MZ");
    dll.resize(0x3c, 0);
    push_u32(dll, 0x40);
    dll.extend_from_slice(b"PE\0\0");
    push_u16(dll, 0x8664);
    push_u16(dll, 2);
    push_u32(dll, 0);
    push_u32(dll, 0);
    push_u32(dll, 0);
    push_u16(dll, 240);
    push_u16(dll, 0x2022); // IMAGE_FILE_DLL
    push_u16(dll, 0x020b);
    dll.extend_from_slice(&[1, 0]);
    push_u32(dll, text_raw as u32);
    push_u32(dll, edata_raw as u32);
    push_u32(dll, 0);
    push_u32(dll, TEXT_RVA);
    push_u32(dll, TEXT_RVA);
    push_u64(dll, DLL_IMAGE_BASE);
    push_u32(dll, SECT_ALIGN as u32);
    push_u32(dll, FILE_ALIGN as u32);
    for w in [6u16, 0, 0, 0, 6, 0] { push_u16(dll, w); }
    push_u32(dll, 0);
    push_u32(dll, img_sz as u32);
    push_u32(dll, HEADERS_SIZE as u32);
    push_u32(dll, 0);
    push_u16(dll, 3);
    push_u16(dll, 0x0140);
    for sz in [0x0010_0000u64, 0x4000, 0x0010_0000, 0x1000] { push_u64(dll, sz); }
    push_u32(dll, 0);
    push_u32(dll, 16);
    push_u32(dll, edata_rva as u32);
    push_u32(dll, edata_len as u32);
    for _ in 1..16 { push_u32(dll, 0); push_u32(dll, 0); }
}

pub fn emit_pe64_dll(ir: &IrModule) -> Result<Vec<u8>, String> {
    let (text_bytes, ranges) = x86_64::compile_module_with_debug(
        ir, OsAbi::Windows, DLL_IMAGE_BASE + TEXT_RVA as u64, 0,
    );
    let mut exports: Vec<(String, u32)> = Vec::new();
    for (i, f) in ir.funcs.iter().enumerate() {
        if f.is_main || f.name.starts_with('_') || f.name.contains("::") { continue; }
        let (start, _) = ranges.get(i).copied().unwrap_or((0, 0));
        exports.push((f.name.clone(), TEXT_RVA + start));
    }
    exports.sort_by(|a, b| a.0.cmp(&b.0));
    let text_raw = align_up(text_bytes.len().max(1), FILE_ALIGN);
    let edata_rva = TEXT_RVA as usize + align_up(text_bytes.len().max(1), SECT_ALIGN);
    let edata = build_edata(edata_rva, &exports);
    let edata_raw = align_up(edata.len(), FILE_ALIGN);
    let img_sz = edata_rva + align_up(edata.len(), SECT_ALIGN);
    let mut dll = Vec::with_capacity(HEADERS_SIZE + text_raw + edata_raw);
    emit_dll_headers(&mut dll, text_raw, edata_raw, edata_rva, edata.len(), img_sz);
    push_sect_hdr(&mut dll, b".text\0\0\0", text_bytes.len() as u32, TEXT_RVA, text_raw as u32, HEADERS_SIZE as u32, 0x6000_0020);
    push_sect_hdr(&mut dll, b".edata\0\0", edata.len() as u32, edata_rva as u32, edata_raw as u32, (HEADERS_SIZE + text_raw) as u32, 0x4000_0040);
    dll.resize(HEADERS_SIZE, 0);
    dll.extend_from_slice(&text_bytes);
    dll.resize(HEADERS_SIZE + text_raw, 0);
    dll.extend_from_slice(&edata);
    dll.resize(HEADERS_SIZE + text_raw + edata_raw, 0);
    Ok(dll)
}
