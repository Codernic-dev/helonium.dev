// SPDX-License-Identifier: Apache-2.0

fn write_ext_len(out: &mut Vec<u8>, mut extra: usize) {
    while extra >= 255 {
        out.push(255);
        extra -= 255;
    }
    out.push(extra as u8);
}

#[inline]
fn hash4(data: &[u8], i: usize) -> usize {
    let v = u32::from_le_bytes([data[i], data[i + 1], data[i + 2], data[i + 3]]);
    ((v.wrapping_mul(2654435761)) >> 20) as usize & 4095
}

fn find_match(src: &[u8], ip: usize, table: &mut [usize; 4096], anchor: usize) -> Option<(usize, usize)> {
    if ip + 4 > src.len() { return None; }
    let h = hash4(src, ip);
    let cand = table[h];
    table[h] = ip;
    if cand >= anchor || ip <= cand || ip - cand > 65535 || cand + 4 > src.len() {
        return None;
    }
    if cand == 0 && src[0..4] != src[ip..ip + 4] { return None; }
    if src[cand..cand + 4] != src[ip..ip + 4] { return None; }
    let mut mlen = 4;
    let limit = src.len().saturating_sub(ip);
    while mlen < limit && src[cand + mlen] == src[ip + mlen] { mlen += 1; }
    Some((ip - cand, mlen))
}

pub fn lz4_compress(src: &[u8]) -> Vec<u8> {
    let mut out = Vec::with_capacity(4 + src.len() + src.len() / 255 + 16);
    out.extend_from_slice(&(src.len() as u32).to_le_bytes());
    if src.is_empty() { return out; }
    let mut table = [usize::MAX; 4096];
    let (mut ip, mut anchor) = (0usize, 0usize);
    while ip + 12 < src.len() {
        let h = hash4(src, ip);
        let cand = table[h];
        table[h] = ip;
        if cand != usize::MAX && ip > cand && ip - cand <= 65535 && src[cand..cand + 4] == src[ip..ip + 4] {
            let mut mlen = 4;
            while ip + mlen + 5 < src.len() && src[cand + mlen] == src[ip + mlen] { mlen += 1; }
            emit_sequence(&mut out, &src[anchor..ip], ip - cand, mlen);
            ip += mlen;
            anchor = ip;
            continue;
        }
        ip += 1;
    }
    let _ = find_match;
    let tail_lit = src.len() - anchor;
    let tok_pos = out.len();
    out.push(((tail_lit.min(15)) << 4) as u8);
    if tail_lit >= 15 { write_ext_len(&mut out, tail_lit - 15); }
    let _ = tok_pos;
    out.extend_from_slice(&src[anchor..]);
    out
}

fn emit_sequence(out: &mut Vec<u8>, lits: &[u8], offset: usize, mlen: usize) {
    let lit_n = lits.len();
    let m_base = mlen - 4;
    let tok = ((lit_n.min(15) << 4) | m_base.min(15)) as u8;
    out.push(tok);
    if lit_n >= 15 { write_ext_len(out, lit_n - 15); }
    out.extend_from_slice(lits);
    out.extend_from_slice(&(offset as u16).to_le_bytes());
    if m_base >= 15 { write_ext_len(out, m_base - 15); }
}

fn read_ext_len(src: &[u8], pos: &mut usize, init: usize) -> Option<usize> {
    let mut total = init;
    if init == 15 {
        loop {
            let b = *src.get(*pos)?;
            *pos += 1;
            total = total.saturating_add(b as usize);
            if b != 255 { break; }
        }
    }
    Some(total)
}

pub fn lz4_decompress(src: &[u8]) -> Option<Vec<u8>> {
    if src.len() < 4 { return None; }
    let exp = u32::from_le_bytes([src[0], src[1], src[2], src[3]]) as usize;
    if exp > 128 * 1024 * 1024 { return None; }
    let mut out = Vec::with_capacity(exp);
    let mut pos = 4usize;
    while pos < src.len() {
        let tok = src[pos];
        pos += 1;
        let lit_len = read_ext_len(src, &mut pos, (tok >> 4) as usize)?;
        if pos + lit_len > src.len() { return None; }
        out.extend_from_slice(&src[pos..pos + lit_len]);
        pos += lit_len;
        if pos >= src.len() { break; }
        if pos + 2 > src.len() { return None; }
        let off = u16::from_le_bytes([src[pos], src[pos + 1]]) as usize;
        pos += 2;
        if off == 0 || off > out.len() { return None; }
        let mlen = read_ext_len(src, &mut pos, (tok & 15) as usize)? + 4;
        for _ in 0..mlen {
            let b = out[out.len() - off];
            out.push(b);
        }
    }
    Some(out)
}
