// SPDX-License-Identifier: Apache-2.0

#[inline]
pub fn enc_blr(rn: u32) -> u32 {
    0xd63f_0000 | (rn << 5)
}

#[inline]
pub fn enc_movz_hw0(rd: u32, imm16: u16) -> u32 {
    0xd280_0000 | ((imm16 as u32) << 5) | rd
}

#[inline]
pub fn enc_movz(rd: u32, imm16: u16, hw: u32) -> u32 {
    0xd280_0000 | (hw << 21) | ((imm16 as u32) << 5) | rd
}

#[inline]
pub fn enc_movk(rd: u32, imm16: u16, hw: u32) -> u32 {
    0xf280_0000 | (hw << 21) | ((imm16 as u32) << 5) | rd
}

pub fn emit_mov_imm64(words: &mut Vec<u32>, rd: u32, val: u64) {
    words.push(enc_movz_hw0(rd, (val & 0xffff) as u16));
    for hw in 1..4u32 {
        let chunk = ((val >> (hw * 16)) & 0xffff) as u16;
        if chunk != 0 {
            words.push(enc_movk(rd, chunk, hw));
        }
    }
}

#[inline]
pub fn enc_orr_mov(rd: u32, rm: u32) -> u32 {
    0xaa00_03e0 | (rm << 16) | rd
}

#[inline]
pub fn enc_add_reg(rd: u32, rn: u32, rm: u32) -> u32 {
    0x8b00_0000 | (rm << 16) | (rn << 5) | rd
}

#[inline]
pub fn enc_sub_reg(rd: u32, rn: u32, rm: u32) -> u32 {
    0xcb00_0000 | (rm << 16) | (rn << 5) | rd
}

#[inline]
pub fn enc_cmp_reg(rn: u32, rm: u32) -> u32 {
    0xeb00_001f | (rm << 16) | (rn << 5)
}

#[inline]
pub fn enc_cset(rd: u32, cond: u32) -> u32 {
    0x9a9f_07e0 | ((cond ^ 1) << 12) | rd
}

#[inline]
pub fn enc_add_imm12(rd: u32, rn: u32, imm12: u32) -> u32 {
    0x9100_0000 | ((imm12 & 0xfff) << 10) | (rn << 5) | rd
}

#[inline]
pub fn enc_sub_imm12(rd: u32, rn: u32, imm12: u32) -> u32 {
    0xd100_0000 | ((imm12 & 0xfff) << 10) | (rn << 5) | rd
}

#[inline]
pub fn enc_sub_sp_imm12(imm12: u32) -> u32 {
    enc_sub_imm12(31, 31, imm12)
}

#[inline]
pub fn enc_add_sp_imm12(imm12: u32) -> u32 {
    enc_add_imm12(31, 31, imm12)
}

#[inline]
pub fn enc_add_from_sp_imm12(rd: u32, imm12: u32) -> u32 {
    enc_add_imm12(rd, 31, imm12)
}

#[inline]
pub fn enc_sub_sp_ext(rm: u32) -> u32 {
    0xcb20_63ff | (rm << 16)
}

#[inline]
pub fn enc_add_rd_sp_ext(rd: u32, rm: u32) -> u32 {
    0x8b20_63e0 | (rm << 16) | rd
}

#[inline]
pub fn enc_ldr64_uimm(rt: u32, rn: u32, slot_idx: u32) -> u32 {
    0xf940_0000 | ((slot_idx & 0xfff) << 10) | (rn << 5) | rt
}

#[inline]
pub fn enc_str64_uimm(rt: u32, rn: u32, slot_idx: u32) -> u32 {
    0xf900_0000 | ((slot_idx & 0xfff) << 10) | (rn << 5) | rt
}

#[inline]
pub fn enc_ldr64_reg(rt: u32, rn: u32, rm: u32) -> u32 {
    0xf860_6800 | (rm << 16) | (rn << 5) | rt
}

#[inline]
pub fn enc_str64_reg(rt: u32, rn: u32, rm: u32) -> u32 {
    0xf820_6800 | (rm << 16) | (rn << 5) | rt
}

#[inline]
pub fn enc_strb_uimm(rt: u32, rn: u32, byte_off: u32) -> u32 {
    0x3900_0000 | ((byte_off & 0xfff) << 10) | (rn << 5) | rt
}

pub fn emit_add_sp_offset(words: &mut Vec<u32>, rd: u32, byte_off: u32) {
    if byte_off < 4096 {
        words.push(enc_add_from_sp_imm12(rd, byte_off));
    } else {
        emit_mov_imm64(words, 12, byte_off as u64);
        words.push(enc_add_rd_sp_ext(rd, 12));
    }
}
