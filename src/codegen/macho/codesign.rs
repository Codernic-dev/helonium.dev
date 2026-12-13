// SPDX-License-Identifier: Apache-2.0

use super::sha256::sha256;

#[inline]
fn read_u32_le(bin: &[u8], off: usize) -> u32 {
    u32::from_le_bytes([bin[off], bin[off + 1], bin[off + 2], bin[off + 3]])
}

#[inline]
fn read_u32_be(bin: &[u8], off: usize) -> u32 {
    u32::from_be_bytes([bin[off], bin[off + 1], bin[off + 2], bin[off + 3]])
}

fn find_code_signature(bin: &[u8]) -> Option<(usize, usize)> {
    if bin.len() < 32 || read_u32_le(bin, 0) != 0xfeed_facf {
        return None;
    }
    let ncmds = read_u32_le(bin, 16) as usize;
    let mut cmd_off = 32usize;
    for _ in 0..ncmds {
        if cmd_off + 8 > bin.len() {
            break;
        }
        let cmd = read_u32_le(bin, cmd_off);
        let cmdsize = read_u32_le(bin, cmd_off + 4) as usize;
        if cmd == 0x1d && cmdsize >= 16 && cmd_off + 16 <= bin.len() {
            let dataoff = read_u32_le(bin, cmd_off + 8) as usize;
            let datasize = read_u32_le(bin, cmd_off + 12) as usize;
            return Some((dataoff, datasize));
        }
        if cmdsize == 0 {
            break;
        }
        cmd_off += cmdsize;
    }
    None
}

fn patch_code_directory_slots(
    bin: &mut [u8],
    cd_off: usize,
    mod_start: usize,
    mod_end: usize,
) {
    if cd_off + 44 > bin.len() || read_u32_be(bin, cd_off) != 0xfade_0c02 {
        return;
    }
    let hash_offset = read_u32_be(bin, cd_off + 16) as usize;
    let n_code_slots = read_u32_be(bin, cd_off + 28) as usize;
    let code_limit = read_u32_be(bin, cd_off + 32) as usize;
    let (hash_size, hash_type, page_shift) = (bin[cd_off + 36] as usize, bin[cd_off + 37], bin[cd_off + 39] as u32);
    if hash_type != 2 || hash_size != 32 || page_shift == 0 || page_shift > 20 {
        return;
    }
    let page_bytes = 1usize << page_shift;
    let first_page = mod_start / page_bytes;
    let last_page = ((mod_end - 1) / page_bytes).min(n_code_slots.saturating_sub(1));
    for page_idx in first_page..=last_page {
        let p_start = page_idx * page_bytes;
        if p_start >= code_limit {
            break;
        }
        let p_end = (p_start + page_bytes).min(code_limit);
        let digest = sha256(&bin[p_start..p_end]);
        let slot_pos = cd_off + hash_offset + page_idx * 32;
        if slot_pos + 32 <= bin.len() {
            bin[slot_pos..slot_pos + 32].copy_from_slice(&digest);
        }
    }
}

pub fn resign_macho_modified_range(
    bin: &mut [u8],
    mod_start: usize,
    mod_end: usize,
) -> Result<(), String> {
    if bin.len() < 32 || mod_start >= mod_end {
        return Ok(());
    }
    let Some((sb_off, sig_datasize)) = find_code_signature(bin) else {
        return Ok(());
    };
    if sb_off + 12 > bin.len() || sb_off + sig_datasize > bin.len() {
        return Err("corrupt LC_CODE_SIGNATURE in host template".to_string());
    }
    if read_u32_be(bin, sb_off) != 0xfade_0cc0 {
        return Err("unexpected SuperBlob magic in LC_CODE_SIGNATURE".to_string());
    }
    let blob_count = read_u32_be(bin, sb_off + 8) as usize;
    for i in 0..blob_count {
        let idx_off = sb_off + 12 + i * 8;
        if idx_off + 8 > bin.len() {
            break;
        }
        let rel_off = read_u32_be(bin, idx_off + 4) as usize;
        patch_code_directory_slots(bin, sb_off + rel_off, mod_start, mod_end);
    }
    Ok(())
}
