// SPDX-License-Identifier: Apache-2.0

use super::deflate::{deflate_compress, deflate_decompress};

struct CdMeta {
    name: String,
    method: u16,
    crc: u32,
    comp_sz: u32,
    uncomp_sz: u32,
    local_off: u32,
}

pub fn crc32(data: &[u8]) -> u32 {
    let mut crc = 0xFFFF_FFFFu32;
    for &b in data {
        crc ^= u32::from(b);
        for _ in 0..8 {
            let mask = (crc & 1).wrapping_neg();
            crc = (crc >> 1) ^ (0xEDB8_8320 & mask);
        }
    }
    !crc
}

fn push_u16(buf: &mut Vec<u8>, v: u16) {
    buf.extend_from_slice(&v.to_le_bytes());
}

fn push_u32(buf: &mut Vec<u8>, v: u32) {
    buf.extend_from_slice(&v.to_le_bytes());
}

fn read_u16(b: &[u8], off: usize) -> Option<u16> {
    let s = b.get(off..off + 2)?;
    Some(u16::from_le_bytes([s[0], s[1]]))
}

fn read_u32(b: &[u8], off: usize) -> Option<u32> {
    let s = b.get(off..off + 4)?;
    Some(u32::from_le_bytes([s[0], s[1], s[2], s[3]]))
}

fn write_local_header(out: &mut Vec<u8>, meta: &CdMeta) {
    let name_bytes = meta.name.as_bytes();
    push_u32(out, 0x0403_4B50);
    push_u16(out, 20);
    push_u16(out, 0x0800);
    push_u16(out, meta.method);
    push_u32(out, 0);
    push_u32(out, meta.crc);
    push_u32(out, meta.comp_sz);
    push_u32(out, meta.uncomp_sz);
    push_u16(out, name_bytes.len() as u16);
    push_u16(out, 0);
    out.extend_from_slice(name_bytes);
}

fn write_cd_header(out: &mut Vec<u8>, meta: &CdMeta) {
    let name_bytes = meta.name.as_bytes();
    push_u32(out, 0x0201_4B50);
    push_u16(out, 20);
    push_u16(out, 20);
    push_u16(out, 0x0800);
    push_u16(out, meta.method);
    push_u32(out, 0);
    push_u32(out, meta.crc);
    push_u32(out, meta.comp_sz);
    push_u32(out, meta.uncomp_sz);
    push_u16(out, name_bytes.len() as u16);
    push_u32(out, 0);
    push_u32(out, 0);
    push_u32(out, 0o644u32 << 16);
    push_u32(out, meta.local_off);
    out.extend_from_slice(name_bytes);
}

pub fn zip_pack_entries(entries: &[(String, Vec<u8>)]) -> Vec<u8> {
    let mut out = Vec::new();
    let mut metas = Vec::with_capacity(entries.len());
    for (name, raw) in entries {
        let crc = crc32(raw);
        let deflated = deflate_compress(raw);
        let (method, payload): (u16, &[u8]) =
            if deflated.len() < raw.len() { (8, &deflated) } else { (0, raw) };
        let meta = CdMeta {
            name: name.clone(),
            method,
            crc,
            comp_sz: payload.len() as u32,
            uncomp_sz: raw.len() as u32,
            local_off: out.len() as u32,
        };
        write_local_header(&mut out, &meta);
        out.extend_from_slice(payload);
        metas.push(meta);
    }
    let cd_off = out.len() as u32;
    for meta in &metas {
        write_cd_header(&mut out, meta);
    }
    let cd_sz = (out.len() as u32).saturating_sub(cd_off);
    let cnt = metas.len() as u16;
    push_u32(&mut out, 0x0605_4B50);
    push_u32(&mut out, 0);
    push_u16(&mut out, cnt);
    push_u16(&mut out, cnt);
    push_u32(&mut out, cd_sz);
    push_u32(&mut out, cd_off);
    push_u16(&mut out, 0);
    out
}

fn find_eocd(zip: &[u8]) -> Option<usize> {
    if zip.len() < 22 { return None; }
    let min_off = zip.len().saturating_sub(65557);
    (min_off..=zip.len() - 22)
        .rev()
        .find(|&i| read_u32(zip, i) == Some(0x0605_4B50))
}

fn unpack_one_cd(zip: &[u8], off: &mut usize) -> Option<(String, Vec<u8>)> {
    if read_u32(zip, *off)? != 0x0201_4B50 { return None; }
    let method = read_u16(zip, *off + 10)?;
    let crc_exp = read_u32(zip, *off + 16)?;
    let comp_sz = read_u32(zip, *off + 20)? as usize;
    let uncomp_sz = read_u32(zip, *off + 24)? as usize;
    let nlen = read_u16(zip, *off + 28)? as usize;
    let xlen = read_u16(zip, *off + 30)? as usize;
    let clen = read_u16(zip, *off + 32)? as usize;
    let loff = read_u32(zip, *off + 42)? as usize;
    let name_bytes = zip.get(*off + 46..*off + 46 + nlen)?;
    let name = String::from_utf8(name_bytes.to_vec()).ok()?;
    *off += 46 + nlen + xlen + clen;
    if read_u32(zip, loff)? != 0x0403_4B50 { return None; }
    let lnlen = read_u16(zip, loff + 26)? as usize;
    let lxlen = read_u16(zip, loff + 28)? as usize;
    let pstart = loff.checked_add(30)?.checked_add(lnlen)?.checked_add(lxlen)?;
    let pend = pstart.checked_add(comp_sz)?;
    let comp = zip.get(pstart..pend)?;
    let raw = match method {
        0 => comp.to_vec(),
        8 => deflate_decompress(comp)?,
        _ => return None,
    };
    if raw.len() != uncomp_sz || crc32(&raw) != crc_exp { return None; }
    Some((name, raw))
}

pub fn zip_unpack_entries(zip: &[u8]) -> Option<Vec<(String, Vec<u8>)>> {
    let eocd = find_eocd(zip)?;
    let total = read_u16(zip, eocd + 10)? as usize;
    let mut off = read_u32(zip, eocd + 16)? as usize;
    let mut out = Vec::with_capacity(total.min(1024));
    for _ in 0..total {
        out.push(unpack_one_cd(zip, &mut off)?);
    }
    Some(out)
}
