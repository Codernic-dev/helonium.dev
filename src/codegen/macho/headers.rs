// SPDX-License-Identifier: Apache-2.0

use super::writer::{align_up, push_padded16, push_u32, push_u64};

pub const TEXT_VMADDR: u64 = 0x0000_0001_0000_0000;
pub const CODE_OFFSET: usize = 0x400; // 1024 bytes reserved for Mach-O header + load commands

#[derive(Copy, Clone, Debug, PartialEq, Eq)]
pub enum CpuArch {
    Arm64,
    X86_64,
}

pub(crate) struct MachoLayout {
    pub(crate) text_filesize: usize,
    pub(crate) data_vmsize: usize,
    pub(crate) sig_off: usize,
    pub(crate) superblob_len: usize,
    pub(crate) cd_len: usize,
    pub(crate) hash_offset: usize,
    pub(crate) n_code_slots: usize,
}

pub(crate) fn compute_layout(code_len: usize, bss_size: usize) -> MachoLayout {
    let raw_text_end = CODE_OFFSET + code_len;
    let text_filesize = align_up(raw_text_end, 0x4000);
    let data_vmsize = if bss_size > 0 { align_up(bss_size, 0x4000) } else { 0 };
    let stroff = text_filesize + 56 + 16;
    let sig_off = align_up(stroff + 8, 16);
    let n_code_slots = sig_off.div_ceil(4096);
    let hash_offset = align_up(88 + 9, 4);
    let cd_len = hash_offset + n_code_slots * 32;
    let superblob_len = 20 + cd_len;
    MachoLayout {
        text_filesize, data_vmsize, sig_off, superblob_len, cd_len, hash_offset, n_code_slots,
    }
}

#[allow(clippy::too_many_arguments)]
pub(crate) fn push_segment64(
    buf: &mut Vec<u8>,
    name: &[u8],
    vmaddr: u64,
    vmsize: u64,
    fileoff: u64,
    filesize: u64,
    maxprot: u32,
    initprot: u32,
    nsects: u32,
) {
    push_u32(buf, 0x19); // LC_SEGMENT_64
    push_u32(buf, 72);
    push_padded16(buf, name);
    push_u64(buf, vmaddr);
    push_u64(buf, vmsize);
    push_u64(buf, fileoff);
    push_u64(buf, filesize);
    push_u32(buf, maxprot);
    push_u32(buf, initprot);
    push_u32(buf, nsects);
    push_u32(buf, 0);
}
