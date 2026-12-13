// SPDX-License-Identifier: Apache-2.0

pub const IV: [u32; 8] = [
    0x6A09E667, 0xBB67AE85, 0x3C6EF372, 0xA54FF53A,
    0x510E527F, 0x9B05688C, 0x1F83D9AB, 0x5BE0CD19,
];
pub(crate) const MSG_PERM: [usize; 16] = [2, 6, 3, 10, 7, 0, 4, 13, 1, 11, 12, 5, 9, 14, 15, 8];
pub(crate) const CHUNK_START: u32 = 1;
pub(crate) const CHUNK_END: u32 = 2;
pub(crate) const PARENT: u32 = 4;
pub(crate) const ROOT: u32 = 8;
pub(crate) const KEYED_HASH: u32 = 16;

#[inline(always)]
fn g(s: &mut [u32; 16], a: usize, b: usize, c: usize, d: usize, mx: u32, my: u32) {
    s[a] = s[a].wrapping_add(s[b]).wrapping_add(mx);
    s[d] = (s[d] ^ s[a]).rotate_right(16);
    s[c] = s[c].wrapping_add(s[d]);
    s[b] = (s[b] ^ s[c]).rotate_right(12);
    s[a] = s[a].wrapping_add(s[b]).wrapping_add(my);
    s[d] = (s[d] ^ s[a]).rotate_right(8);
    s[c] = s[c].wrapping_add(s[d]);
    s[b] = (s[b] ^ s[c]).rotate_right(7);
}

pub(crate) fn compress(cv: &[u32; 8], block: &[u32; 16], ctr: u64, len: u32, flags: u32) -> [u32; 16] {
    let mut s = [
        cv[0], cv[1], cv[2], cv[3], cv[4], cv[5], cv[6], cv[7],
        IV[0], IV[1], IV[2], IV[3], ctr as u32, (ctr >> 32) as u32, len, flags,
    ];
    let mut m = *block;
    for _ in 0..7 {
        g(&mut s, 0, 4, 8, 12, m[0], m[1]); g(&mut s, 1, 5, 9, 13, m[2], m[3]);
        g(&mut s, 2, 6, 10, 14, m[4], m[5]); g(&mut s, 3, 7, 11, 15, m[6], m[7]);
        g(&mut s, 0, 5, 10, 15, m[8], m[9]); g(&mut s, 1, 6, 11, 12, m[10], m[11]);
        g(&mut s, 2, 7, 8, 13, m[12], m[13]); g(&mut s, 3, 4, 9, 14, m[14], m[15]);
        let mut next = [0u32; 16];
        for i in 0..16 { next[i] = m[MSG_PERM[i]]; }
        m = next;
    }
    let mut out = [0u32; 16];
    for i in 0..8 {
        out[i] = s[i] ^ s[i + 8];
        out[i + 8] = s[i + 8] ^ cv[i];
    }
    out
}

pub(crate) fn le_words(bytes: &[u8]) -> [u32; 16] {
    let mut w = [0u32; 16];
    for (i, chunk) in bytes.chunks(4).enumerate().take(16) {
        let mut b = [0u8; 4];
        b[..chunk.len()].copy_from_slice(chunk);
        w[i] = u32::from_le_bytes(b);
    }
    w
}

pub(crate) fn words_to_bytes(words: &[u32], out: &mut [u8; 32]) {
    for (i, word) in words.iter().enumerate().take(8) {
        out[i * 4..i * 4 + 4].copy_from_slice(&word.to_le_bytes());
    }
}

pub(crate) fn parent_cv(left: &[u32; 8], right: &[u32; 8], key: &[u32; 8], flags: u32) -> [u32; 8] {
    let mut block = [0u32; 16];
    block[..8].copy_from_slice(left);
    block[8..].copy_from_slice(right);
    let full = compress(key, &block, 0, 64, flags | PARENT);
    let mut out = [0u32; 8];
    out.copy_from_slice(&full[..8]);
    out
}
