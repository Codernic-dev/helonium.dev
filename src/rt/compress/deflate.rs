// SPDX-License-Identifier: Apache-2.0

struct BitWriter {
    out: Vec<u8>,
    buf: u32,
    bits: u8,
}

impl BitWriter {
    fn new() -> Self { Self { out: Vec::new(), buf: 0, bits: 0 } }
    fn write_bits(&mut self, val: u32, n: u8) {
        self.buf |= val << self.bits;
        self.bits += n;
        while self.bits >= 8 {
            self.out.push((self.buf & 0xff) as u8);
            self.buf >>= 8;
            self.bits -= 8;
        }
    }
    fn write_rev_bits(&mut self, code: u32, n: u8) {
        let mut r = 0u32;
        for i in 0..n { r = (r << 1) | ((code >> i) & 1); }
        self.write_bits(r, n);
    }
    fn finish(mut self) -> Vec<u8> {
        if self.bits > 0 { self.out.push((self.buf & 0xff) as u8); }
        self.out
    }
}

struct BitReader<'a> {
    src: &'a [u8],
    byte: usize,
    bit: u8,
}

impl<'a> BitReader<'a> {
    fn new(src: &'a [u8]) -> Self { Self { src, byte: 0, bit: 0 } }
    fn read_bits(&mut self, n: u8) -> Option<u32> {
        let mut val = 0u32;
        for i in 0..n {
            if self.byte >= self.src.len() { return None; }
            let b = (self.src[self.byte] >> self.bit) & 1;
            val |= (b as u32) << i;
            self.bit += 1;
            if self.bit == 8 { self.bit = 0; self.byte += 1; }
        }
        Some(val)
    }
    fn align(&mut self) {
        if self.bit > 0 { self.bit = 0; self.byte += 1; }
    }
    fn read_u16_aligned(&mut self) -> Option<u16> {
        self.align();
        if self.byte + 2 > self.src.len() { return None; }
        let v = u16::from_le_bytes([self.src[self.byte], self.src[self.byte + 1]]);
        self.byte += 2;
        Some(v)
    }
}

fn emit_fixed_lit(bw: &mut BitWriter, sym: u16) {
    if sym <= 143 { bw.write_rev_bits(0x30 + sym as u32, 8); }
    else if sym <= 255 { bw.write_rev_bits(0x190 + (sym - 144) as u32, 9); }
    else if sym <= 279 { bw.write_rev_bits((sym - 256) as u32, 7); }
    else { bw.write_rev_bits(0xc0 + (sym - 280) as u32, 8); }
}

const LEN_BASE: [u16; 29] = [3,4,5,6,7,8,9,10,11,13,15,17,19,23,27,31,35,43,51,59,67,83,99,115,131,163,195,227,258];
const LEN_EXTRA: [u8; 29] = [0,0,0,0,0,0,0,0,1,1,1,1,2,2,2,2,3,3,3,3,4,4,4,4,5,5,5,5,0];
const DIST_BASE: [u16; 30] = [1,2,3,4,5,7,9,13,17,25,33,49,65,97,129,193,257,385,513,769,1025,1537,2049,3073,4097,6145,8193,12289,16385,24577];
const DIST_EXTRA: [u8; 30] = [0,0,0,0,1,1,2,2,3,3,4,4,5,5,6,6,7,7,8,8,9,9,10,10,11,11,12,12,13,13];

fn emit_match(bw: &mut BitWriter, len: usize, dist: usize) {
    let lidx = LEN_BASE.iter().rposition(|&b| (b as usize) <= len).unwrap_or(0);
    emit_fixed_lit(bw, 257 + lidx as u16);
    if LEN_EXTRA[lidx] > 0 { bw.write_bits((len - LEN_BASE[lidx] as usize) as u32, LEN_EXTRA[lidx]); }
    let didx = DIST_BASE.iter().rposition(|&b| (b as usize) <= dist).unwrap_or(0);
    bw.write_rev_bits(didx as u32, 5);
    if DIST_EXTRA[didx] > 0 { bw.write_bits((dist - DIST_BASE[didx] as usize) as u32, DIST_EXTRA[didx]); }
}

pub fn deflate_compress(src: &[u8]) -> Vec<u8> {
    let mut bw = BitWriter::new();
    bw.write_bits(1, 1);
    bw.write_bits(1, 2);
    let mut head = [usize::MAX; 4096];
    let mut i = 0usize;
    while i < src.len() {
        if i + 3 <= src.len() {
            let h = (((src[i] as usize) << 8) ^ ((src[i + 1] as usize) << 4) ^ (src[i + 2] as usize)) & 4095;
            let cand = head[h];
            head[h] = i;
            if cand != usize::MAX && i > cand && i - cand <= 32768 && src[cand..cand + 3] == src[i..i + 3] {
                let mut m = 3usize;
                while m < 258 && i + m < src.len() && src[cand + m] == src[i + m] { m += 1; }
                emit_match(&mut bw, m, i - cand);
                i += m;
                continue;
            }
        }
        emit_fixed_lit(&mut bw, src[i] as u16);
        i += 1;
    }
    emit_fixed_lit(&mut bw, 256);
    bw.finish()
}

fn read_fixed_lit(br: &mut BitReader<'_>) -> Option<u16> {
    let mut code = 0u32;
    for len in 1..=9u8 {
        code = (code << 1) | br.read_bits(1)?;
        if len == 7 && code <= 23 { return Some(256 + code as u16); }
        if len == 8 && (0x30..=0xbf).contains(&code) { return Some((code - 0x30) as u16); }
        if len == 8 && (0xc0..=0xc7).contains(&code) { return Some(280 + (code - 0xc0) as u16); }
        if len == 9 && (0x190..=0x1ff).contains(&code) { return Some(144 + (code - 0x190) as u16); }
    }
    None
}

pub fn deflate_decompress(src: &[u8]) -> Option<Vec<u8>> {
    let mut br = BitReader::new(src);
    let mut out = Vec::new();
    loop {
        let bfinal = br.read_bits(1)?;
        let btype = br.read_bits(2)?;
        if btype == 0 {
            let len = br.read_u16_aligned()? as usize;
            let _nlen = br.read_u16_aligned()?;
            if br.byte + len > src.len() { return None; }
            out.extend_from_slice(&src[br.byte..br.byte + len]);
            br.byte += len;
        } else if btype == 1 {
            inflate_fixed_block(&mut br, &mut out)?;
        } else { return None; }
        if bfinal == 1 { break; }
    }
    Some(out)
}

fn inflate_fixed_block(br: &mut BitReader<'_>, out: &mut Vec<u8>) -> Option<()> {
    loop {
        let sym = read_fixed_lit(br)?;
        if sym < 256 { out.push(sym as u8); }
        else if sym == 256 { break Some(()); }
        else {
            let lidx = (sym - 257) as usize;
            let len = LEN_BASE.get(lidx).copied()? as usize + br.read_bits(*LEN_EXTRA.get(lidx)?)? as usize;
            let mut dcode = 0u32;
            for _ in 0..5 { dcode = (dcode << 1) | br.read_bits(1)?; }
            let didx = dcode as usize;
            let dist = DIST_BASE.get(didx).copied()? as usize + br.read_bits(*DIST_EXTRA.get(didx)?)? as usize;
            if dist == 0 || dist > out.len() { return None; }
            for _ in 0..len { out.push(out[out.len() - dist]); }
        }
    }
}
