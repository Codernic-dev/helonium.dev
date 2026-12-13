// SPDX-License-Identifier: Apache-2.0

use super::sha256_hmac::constant_time_eq;

fn quarter_round(s: &mut [u32; 16], a: usize, b: usize, c: usize, d: usize) {
    s[a] = s[a].wrapping_add(s[b]); s[d] = (s[d] ^ s[a]).rotate_left(16);
    s[c] = s[c].wrapping_add(s[d]); s[b] = (s[b] ^ s[c]).rotate_left(12);
    s[a] = s[a].wrapping_add(s[b]); s[d] = (s[d] ^ s[a]).rotate_left(8);
    s[c] = s[c].wrapping_add(s[d]); s[b] = (s[b] ^ s[c]).rotate_left(7);
}

fn chacha20_block(key: &[u8; 32], nonce: &[u8; 12], counter: u32) -> [u8; 64] {
    let mut s: [u32; 16] = [
        0x61707865, 0x3320646e, 0x79622d32, 0x6b206574,
        u32::from_le_bytes([key[0], key[1], key[2], key[3]]),
        u32::from_le_bytes([key[4], key[5], key[6], key[7]]),
        u32::from_le_bytes([key[8], key[9], key[10], key[11]]),
        u32::from_le_bytes([key[12], key[13], key[14], key[15]]),
        u32::from_le_bytes([key[16], key[17], key[18], key[19]]),
        u32::from_le_bytes([key[20], key[21], key[22], key[23]]),
        u32::from_le_bytes([key[24], key[25], key[26], key[27]]),
        u32::from_le_bytes([key[28], key[29], key[30], key[31]]),
        counter,
        u32::from_le_bytes([nonce[0], nonce[1], nonce[2], nonce[3]]),
        u32::from_le_bytes([nonce[4], nonce[5], nonce[6], nonce[7]]),
        u32::from_le_bytes([nonce[8], nonce[9], nonce[10], nonce[11]]),
    ];
    let orig = s;
    for _ in 0..10 {
        quarter_round(&mut s, 0, 4, 8, 12);
        quarter_round(&mut s, 1, 5, 9, 13);
        quarter_round(&mut s, 2, 6, 10, 14);
        quarter_round(&mut s, 3, 7, 11, 15);
        quarter_round(&mut s, 0, 5, 10, 15);
        quarter_round(&mut s, 1, 6, 11, 12);
        quarter_round(&mut s, 2, 7, 8, 13);
        quarter_round(&mut s, 3, 4, 9, 14);
    }
    let mut out = [0u8; 64];
    for (i, (&w, &init)) in s.iter().zip(orig.iter()).enumerate() {
        out[i * 4..i * 4 + 4].copy_from_slice(&w.wrapping_add(init).to_le_bytes());
    }
    out
}

fn chacha20_crypt(key: &[u8; 32], nonce: &[u8; 12], counter: u32, data: &[u8]) -> Vec<u8> {
    let mut out = Vec::with_capacity(data.len());
    let mut ctr = counter;
    for chunk in data.chunks(64) {
        let block = chacha20_block(key, nonce, ctr);
        ctr = ctr.wrapping_add(1);
        for (&b, &k) in chunk.iter().zip(block.iter()) {
            out.push(b ^ k);
        }
    }
    out
}

fn poly1305_round(h: &mut [u64; 5], r: &[u64; 5], s: &[u64; 4], m: &[u64; 5]) {
    for i in 0..5 { h[i] += m[i]; }
    let d0 = h[0] * r[0] + h[1] * s[3] + h[2] * s[2] + h[3] * s[1] + h[4] * s[0];
    let d1 = h[0] * r[1] + h[1] * r[0] + h[2] * s[3] + h[3] * s[2] + h[4] * s[1];
    let d2 = h[0] * r[2] + h[1] * r[1] + h[2] * r[0] + h[3] * s[3] + h[4] * s[2];
    let d3 = h[0] * r[3] + h[1] * r[2] + h[2] * r[1] + h[3] * r[0] + h[4] * s[3];
    let d4 = h[0] * r[4] + h[1] * r[3] + h[2] * r[2] + h[3] * r[1] + h[4] * r[0];

    let c0 = d0 >> 26; h[0] = d0 & 0x03ffffff;
    let t1 = d1 + c0; let c1 = t1 >> 26; h[1] = t1 & 0x03ffffff;
    let t2 = d2 + c1; let c2 = t2 >> 26; h[2] = t2 & 0x03ffffff;
    let t3 = d3 + c2; let c3 = t3 >> 26; h[3] = t3 & 0x03ffffff;
    let t4 = d4 + c3; let c4 = t4 >> 26; h[4] = t4 & 0x03ffffff;
    h[0] += c4 * 5;
    let c = h[0] >> 26; h[0] &= 0x03ffffff; h[1] += c;
}

fn poly1305_mac(key: &[u8; 32], msg: &[u8]) -> [u8; 16] {
    let r_raw = [
        key[0], key[1], key[2], key[3] & 15, key[4] & 252, key[5], key[6], key[7] & 15,
        key[8] & 252, key[9], key[10], key[11] & 15, key[12] & 252, key[13], key[14], key[15] & 15,
    ];
    let r = [
        (u32::from_le_bytes([r_raw[0], r_raw[1], r_raw[2], r_raw[3]]) & 0x03ffffff) as u64,
        ((u32::from_le_bytes([r_raw[3], r_raw[4], r_raw[5], r_raw[6]]) >> 2) & 0x03ffff03) as u64,
        ((u32::from_le_bytes([r_raw[6], r_raw[7], r_raw[8], r_raw[9]]) >> 4) & 0x03ffc0ff) as u64,
        ((u32::from_le_bytes([r_raw[9], r_raw[10], r_raw[11], r_raw[12]]) >> 6) & 0x03f03fff) as u64,
        ((u32::from_le_bytes([r_raw[12], r_raw[13], r_raw[14], r_raw[15]]) >> 8) & 0x000fffff) as u64,
    ];
    let s_mul = [r[1] * 5, r[2] * 5, r[3] * 5, r[4] * 5];
    let mut h = [0u64; 5];
    for chunk in msg.chunks(16) {
        let mut buf = [0u8; 17];
        buf[..chunk.len()].copy_from_slice(chunk);
        buf[chunk.len()] = 1;
        let m = [
            (u32::from_le_bytes([buf[0], buf[1], buf[2], buf[3]]) & 0x03ffffff) as u64,
            ((u32::from_le_bytes([buf[3], buf[4], buf[5], buf[6]]) >> 2) & 0x03ffffff) as u64,
            ((u32::from_le_bytes([buf[6], buf[7], buf[8], buf[9]]) >> 4) & 0x03ffffff) as u64,
            ((u32::from_le_bytes([buf[9], buf[10], buf[11], buf[12]]) >> 6) & 0x03ffffff) as u64,
            (u32::from_le_bytes([buf[12], buf[13], buf[14], buf[15]]) >> 8) as u64 | ((buf[16] as u64) << 24),
        ];
        poly1305_round(&mut h, &r, &s_mul, &m);
    }
    finalize_poly1305(h, &key[16..32])
}

fn finalize_poly1305(mut h: [u64; 5], s_bytes: &[u8]) -> [u8; 16] {
    let mut c = h[1] >> 26; h[1] &= 0x03ffffff; h[2] += c;
    c = h[2] >> 26; h[2] &= 0x03ffffff; h[3] += c;
    c = h[3] >> 26; h[3] &= 0x03ffffff; h[4] += c;
    c = h[4] >> 26; h[4] &= 0x03ffffff; h[0] += c * 5;
    c = h[0] >> 26; h[0] &= 0x03ffffff; h[1] += c;

    let (mut g0, mut g1, mut g2, mut g3, mut g4) = (h[0] + 5, h[1], h[2], h[3], h[4]);
    c = g0 >> 26; g0 &= 0x03ffffff; g1 += c;
    c = g1 >> 26; g1 &= 0x03ffffff; g2 += c;
    c = g2 >> 26; g2 &= 0x03ffffff; g3 += c;
    c = g3 >> 26; g3 &= 0x03ffffff; g4 += c;
    let mask = (g4 >> 26).wrapping_sub(1);
    let gmask = !mask;
    h[0] = (h[0] & mask) | (g0 & gmask);
    h[1] = (h[1] & mask) | (g1 & gmask);
    h[2] = (h[2] & mask) | (g2 & gmask);
    h[3] = (h[3] & mask) | (g3 & gmask);
    h[4] = (h[4] & mask) | ((g4 & 0x03ffffff) & gmask);

    let low = h[0] | (h[1] << 26) | ((h[2] & 0xfff) << 52);
    let high = (h[2] >> 12) | (h[3] << 14) | (h[4] << 40);
    let s0 = u64::from_le_bytes([s_bytes[0], s_bytes[1], s_bytes[2], s_bytes[3], s_bytes[4], s_bytes[5], s_bytes[6], s_bytes[7]]);
    let s1 = u64::from_le_bytes([s_bytes[8], s_bytes[9], s_bytes[10], s_bytes[11], s_bytes[12], s_bytes[13], s_bytes[14], s_bytes[15]]);
    let (f0, carry) = low.overflowing_add(s0);
    let f1 = high.wrapping_add(s1).wrapping_add(carry as u64);
    let mut out = [0u8; 16];
    out[0..8].copy_from_slice(&f0.to_le_bytes());
    out[8..16].copy_from_slice(&f1.to_le_bytes());
    out
}

fn compute_aead_tag(key: &[u8; 32], nonce: &[u8; 12], cipher: &[u8]) -> [u8; 16] {
    let poly_block = chacha20_block(key, nonce, 0);
    let mut poly_key = [0u8; 32];
    poly_key.copy_from_slice(&poly_block[..32]);
    let mut mac_input = Vec::with_capacity(cipher.len() + 32);
    mac_input.extend_from_slice(cipher);
    while (mac_input.len() % 16) != 0 { mac_input.push(0); }
    mac_input.extend_from_slice(&0u64.to_le_bytes());
    mac_input.extend_from_slice(&(cipher.len() as u64).to_le_bytes());
    poly1305_mac(&poly_key, &mac_input)
}

pub fn chacha20_seal(key: &[u8], nonce: &[u8], plain: &[u8]) -> Vec<u8> {
    if key.len() < 32 || nonce.len() < 12 { return Vec::new(); }
    let mut k = [0u8; 32];
    k.copy_from_slice(&key[..32]);
    let mut n = [0u8; 12];
    n.copy_from_slice(&nonce[..12]);
    let cipher = chacha20_crypt(&k, &n, 1, plain);
    let tag = compute_aead_tag(&k, &n, &cipher);
    let mut out = Vec::with_capacity(cipher.len() + 16);
    out.extend_from_slice(&cipher);
    out.extend_from_slice(&tag);
    out
}

pub fn chacha20_open(key: &[u8], nonce: &[u8], cipher_tag: &[u8]) -> Vec<u8> {
    if key.len() < 32 || nonce.len() < 12 || cipher_tag.len() < 16 { return Vec::new(); }
    let mut k = [0u8; 32];
    k.copy_from_slice(&key[..32]);
    let mut n = [0u8; 12];
    n.copy_from_slice(&nonce[..12]);
    let cipher_len = cipher_tag.len() - 16;
    let cipher = &cipher_tag[..cipher_len];
    let tag = &cipher_tag[cipher_len..];
    let expected_tag = compute_aead_tag(&k, &n, cipher);
    if !constant_time_eq(tag, &expected_tag) {
        return Vec::new();
    }
    chacha20_crypt(&k, &n, 1, cipher)
}
