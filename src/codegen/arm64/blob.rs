// SPDX-License-Identifier: Apache-2.0

pub enum FixupKind {
    Branch26 {
        inst_idx: usize,
        target_byte_off: usize,
    },
    FuncCall {
        inst_idx: usize,
        func_idx: usize,
    },
    HelperCall {
        inst_idx: usize,
        helper_byte_off: usize,
    },
    StrAddr {
        adrp_idx: usize,
        add_idx: usize,
        str_id: u32,
    },
    CodeAddr {
        adrp_idx: usize,
        add_idx: usize,
        target_byte_off: usize,
    },
    FuncAddr {
        adrp_idx: usize,
        add_idx: usize,
        func_idx: usize,
    },
}

pub struct PendingLabelBranch {
    pub inst_idx: usize,
    pub label_id: u32,
}

#[inline]
pub fn read_u32(buf: &[u8], inst_idx: usize) -> u32 {
    let p = inst_idx * 4;
    u32::from_le_bytes([buf[p], buf[p + 1], buf[p + 2], buf[p + 3]])
}

#[inline]
pub fn write_u32(buf: &mut [u8], inst_idx: usize, val: u32) {
    let p = inst_idx * 4;
    buf[p..p + 4].copy_from_slice(&val.to_le_bytes());
}

pub fn patch_b26(buf: &mut [u8], inst_idx: usize, target_byte_off: usize) {
    let pc = (inst_idx * 4) as i64;
    let delta_words = ((target_byte_off as i64) - pc) >> 2;
    let old = read_u32(buf, inst_idx);
    let op_mask = old & 0xfc00_0000;
    let patched = op_mask | ((delta_words as u32) & 0x03ff_ffff);
    write_u32(buf, inst_idx, patched);
}

pub fn patch_adrp_add(
    out: &mut [u8],
    base_vaddr: u64,
    adrp_idx: usize,
    add_idx: usize,
    target_byte_off: usize,
) {
    let pc_vaddr = base_vaddr + (adrp_idx * 4) as u64;
    let target_vaddr = base_vaddr + target_byte_off as u64;
    let pc_page = pc_vaddr & !0xfff;
    let target_page = target_vaddr & !0xfff;
    let page_delta = ((target_page as i64) - (pc_page as i64)) >> 12;
    let immlo = (page_delta as u32) & 0x3;
    let immhi = ((page_delta as u32) >> 2) & 0x7ffff;

    let old_adrp = read_u32(out, adrp_idx);
    let rd = old_adrp & 0x1f;
    let new_adrp = 0x9000_0000 | (immlo << 29) | (immhi << 5) | rd;
    write_u32(out, adrp_idx, new_adrp);

    let page_off12 = (target_vaddr & 0xfff) as u32;
    let old_add = read_u32(out, add_idx);
    let add_rd = old_add & 0x1f;
    let new_add = 0x9100_0000 | (page_off12 << 10) | (add_rd << 5) | add_rd;
    write_u32(out, add_idx, new_add);
}

fn apply_single_fixup(
    out: &mut [u8],
    fx: FixupKind,
    func_offsets: &[usize],
    str_offsets: &[usize],
    base_vaddr: u64,
) {
    match fx {
        FixupKind::Branch26 { inst_idx, target_byte_off } => patch_b26(out, inst_idx, target_byte_off),
        FixupKind::FuncCall { inst_idx, func_idx } => patch_b26(out, inst_idx, func_offsets[func_idx]),
        FixupKind::HelperCall { inst_idx, helper_byte_off } => patch_b26(out, inst_idx, helper_byte_off),
        FixupKind::StrAddr { adrp_idx, add_idx, str_id } => {
            patch_adrp_add(out, base_vaddr, adrp_idx, add_idx, str_offsets[str_id as usize]);
        }
        FixupKind::CodeAddr { adrp_idx, add_idx, target_byte_off } => {
            patch_adrp_add(out, base_vaddr, adrp_idx, add_idx, target_byte_off);
        }
        FixupKind::FuncAddr { adrp_idx, add_idx, func_idx } => {
            patch_adrp_add(out, base_vaddr, adrp_idx, add_idx, func_offsets[func_idx]);
        }
    }
}

pub fn finalize_arm64_blob(
    words: &[u32],
    all_strings: &[Vec<u8>],
    fixups: Vec<FixupKind>,
    func_byte_offsets: &[usize],
    base_vaddr: u64,
) -> Vec<u8> {
    let mut out = Vec::with_capacity(words.len() * 4 + 512);
    for &w in words {
        out.extend_from_slice(&w.to_le_bytes());
    }
    while out.len() % 8 != 0 {
        out.push(0);
    }
    let mut str_offsets = Vec::with_capacity(all_strings.len());
    for s in all_strings {
        str_offsets.push(out.len());
        out.extend_from_slice(s);
        out.push(0);
    }
    for fx in fixups {
        apply_single_fixup(&mut out, fx, func_byte_offsets, &str_offsets, base_vaddr);
    }
    out
}
