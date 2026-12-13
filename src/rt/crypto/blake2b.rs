// SPDX-License-Identifier: Apache-2.0

use super::zeroize::zeroize_u64;

const IV: [u64; 8] = [
    0x6a09e667f3bcc908, 0xbb67ae8584caa73b, 0x3c6ef372fe94f82b, 0xa54ff53a5f1d36f1,
    0x510e527fade682d1, 0x9b05688c2b3e6c1f, 0x1f83d9abfb41bd6b, 0x5be0cd19137e2179,
];

const SIGMA: [[usize; 16]; 10] = [
    [0, 1, 2, 3, 4, 5, 6, 7, 8, 9, 10, 11, 12, 13, 14, 15],
    [14, 10, 4, 8, 9, 15, 13, 6, 1, 12, 0, 2, 11, 7, 5, 3],
    [11, 8, 12, 0, 5, 2, 15, 13, 10, 14, 3, 6, 7, 1, 9, 4],
    [7, 9, 3, 1, 13, 12, 11, 14, 2, 6, 5, 10, 4, 0, 15, 8],
    [9, 0, 5, 7, 2, 4, 10, 15, 14, 1, 11, 12, 6, 8, 3, 13],
    [2, 12, 6, 10, 0, 11, 8, 3, 4, 13, 7, 5, 15, 14, 1, 9],
    [12, 5, 1, 15, 14, 13, 4, 10, 0, 7, 6, 3, 9, 2, 8, 11],
    [13, 11, 7, 14, 12, 1, 3, 9, 5, 0, 15, 4, 8, 6, 2, 10],
    [6, 15, 14, 9, 11, 3, 0, 8, 12, 2, 13, 7, 1, 4, 10, 5],
    [10, 2, 8, 4, 7, 6, 1, 5, 15, 11, 9, 14, 3, 12, 13, 0],
];

fn mix_g(v: &mut [u64; 16], a: usize, b: usize, c: usize, d: usize, x: u64, y: u64) {
    v[a] = v[a].wrapping_add(v[b]).wrapping_add(x);
    v[d] = (v[d] ^ v[a]).rotate_right(32);
    v[c] = v[c].wrapping_add(v[d]);
    v[b] = (v[b] ^ v[c]).rotate_right(24);
    v[a] = v[a].wrapping_add(v[b]).wrapping_add(y);
    v[d] = (v[d] ^ v[a]).rotate_right(16);
    v[c] = v[c].wrapping_add(v[d]);
    v[b] = (v[b] ^ v[c]).rotate_right(63);
}

fn compress(h: &mut [u64; 8], block: &[u8; 128], t: u128, last: bool) {
    let mut m = [0u64; 16];
    for (i, w) in m.iter_mut().enumerate() {
        let o = i * 8;
        *w = u64::from_le_bytes([
            block[o], block[o + 1], block[o + 2], block[o + 3],
            block[o + 4], block[o + 5], block[o + 6], block[o + 7],
        ]);
    }
    let mut v = [0u64; 16];
    v[..8].copy_from_slice(h);
    v[8..].copy_from_slice(&IV);
    v[12] ^= t as u64;
    v[13] ^= (t >> 64) as u64;
    if last { v[14] = !v[14]; }
    for r in 0..12 {
        let s = &SIGMA[r % 10];
        mix_g(&mut v, 0, 4, 8, 12, m[s[0]], m[s[1]]);
        mix_g(&mut v, 1, 5, 9, 13, m[s[2]], m[s[3]]);
        mix_g(&mut v, 2, 6, 10, 14, m[s[4]], m[s[5]]);
        mix_g(&mut v, 3, 7, 11, 15, m[s[6]], m[s[7]]);
        mix_g(&mut v, 0, 5, 10, 15, m[s[8]], m[s[9]]);
        mix_g(&mut v, 1, 6, 11, 12, m[s[10]], m[s[11]]);
        mix_g(&mut v, 2, 7, 8, 13, m[s[12]], m[s[13]]);
        mix_g(&mut v, 3, 4, 9, 14, m[s[14]], m[s[15]]);
    }
    for i in 0..8 { h[i] ^= v[i] ^ v[i + 8]; }
    zeroize_u64(&mut v);
    zeroize_u64(&mut m);
}

pub fn blake2b(input: &[u8], out_len: usize) -> Vec<u8> {
    let out_len = out_len.clamp(1, 64);
    let mut h = IV;
    h[0] ^= 0x0101_0000 ^ (out_len as u64);
    let mut pos = 0usize;
    let mut t = 0u128;
    while pos + 128 < input.len() {
        let mut blk = [0u8; 128];
        blk.copy_from_slice(&input[pos..pos + 128]);
        t += 128;
        compress(&mut h, &blk, t, false);
        pos += 128;
    }
    let mut last_blk = [0u8; 128];
    let rem = input.len() - pos;
    last_blk[..rem].copy_from_slice(&input[pos..]);
    t += rem as u128;
    compress(&mut h, &last_blk, t, true);
    let mut out = Vec::with_capacity(64);
    for w in h { out.extend_from_slice(&w.to_le_bytes()); }
    zeroize_u64(&mut h);
    out.truncate(out_len);
    out
}

pub fn blake2b_long(out_len: usize, input: &[u8]) -> Vec<u8> {
    let mut buf = Vec::with_capacity(4 + input.len());
    buf.extend_from_slice(&(out_len as u32).to_le_bytes());
    buf.extend_from_slice(input);
    if out_len <= 64 {
        return blake2b(&buf, out_len);
    }
    let mut out = Vec::with_capacity(out_len);
    let mut v = blake2b(&buf, 64);
    out.extend_from_slice(&v[..32]);
    let r = out_len.div_ceil(32) - 2;
    for _ in 1..r {
        v = blake2b(&v, 64);
        out.extend_from_slice(&v[..32]);
    }
    let rem = out_len - out.len();
    let last = blake2b(&v, rem);
    out.extend_from_slice(&last);
    out
}
