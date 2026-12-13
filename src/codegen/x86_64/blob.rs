// SPDX-License-Identifier: Apache-2.0

#[derive(Clone, Copy, Debug)]
pub enum Fixup {
    Rel32 { disp_pos: usize, target_off: usize },
    FuncCall { disp_pos: usize, func_idx: usize },
    StrRip { disp_pos: usize, str_id: u32 },
    WinIat { disp_pos: usize, slot_idx: u32 },
}

pub struct PendingLbl {
    pub disp_pos: usize,
    pub label_id: u32,
}

fn apply_fixup(
    code: &mut [u8],
    fx: Fixup,
    func_offsets: &[usize],
    str_offsets: &[usize],
    text_vaddr: u64,
    iat_vaddr: u64,
) {
    match fx {
        Fixup::Rel32 { disp_pos, target_off } => {
            let next_ip = (disp_pos + 4) as i64;
            let rel = (target_off as i64 - next_ip) as i32;
            code[disp_pos..disp_pos + 4].copy_from_slice(&rel.to_le_bytes());
        }
        Fixup::FuncCall { disp_pos, func_idx } => {
            let next_ip = (disp_pos + 4) as i64;
            let rel = (func_offsets[func_idx] as i64 - next_ip) as i32;
            code[disp_pos..disp_pos + 4].copy_from_slice(&rel.to_le_bytes());
        }
        Fixup::StrRip { disp_pos, str_id } => {
            let next_ip = (disp_pos + 4) as i64;
            let rel = (str_offsets[str_id as usize] as i64 - next_ip) as i32;
            code[disp_pos..disp_pos + 4].copy_from_slice(&rel.to_le_bytes());
        }
        Fixup::WinIat { disp_pos, slot_idx } => {
            let next_ip_vaddr = text_vaddr + (disp_pos + 4) as u64;
            let target_vaddr = iat_vaddr + (slot_idx as u64) * 8;
            let rel = (target_vaddr as i64 - next_ip_vaddr as i64) as i32;
            code[disp_pos..disp_pos + 4].copy_from_slice(&rel.to_le_bytes());
        }
    }
}

pub fn finalize_x64_blob(
    code: &mut Vec<u8>,
    all_strings: &[Vec<u8>],
    fixups: Vec<Fixup>,
    func_offsets: &[usize],
    text_vaddr: u64,
    iat_vaddr: u64,
) {
    while !code.len().is_multiple_of(8) {
        code.push(0);
    }
    let mut str_offsets = Vec::with_capacity(all_strings.len());
    for s in all_strings {
        str_offsets.push(code.len());
        code.extend_from_slice(s);
        code.push(0);
    }
    for fx in fixups {
        apply_fixup(code, fx, func_offsets, &str_offsets, text_vaddr, iat_vaddr);
    }
}
