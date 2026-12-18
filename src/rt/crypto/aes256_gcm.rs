// SPDX-License-Identifier: Apache-2.0

use super::aes256::Aes256Key;
use super::sha256_hmac::constant_time_eq;
use super::zeroize::zeroize_bytes;

fn gf128_mul(x: &[u8; 16], y: &[u8; 16]) -> [u8; 16] {
    let mut z = 0u128;
    let mut v = u128::from_be_bytes(*y);
    let x_u = u128::from_be_bytes(*x);
    let r = 0xe100_0000_0000_0000_0000_0000_0000_0000u128;
    for i in 0..128 {
        let bit = (x_u >> (127 - i)) & 1;
        let mask = 0u128.wrapping_sub(bit);
        z ^= v & mask;
        let lsb = v & 1;
        v >>= 1;
        v ^= r & 0u128.wrapping_sub(lsb);
    }
    z.to_be_bytes()
}

fn ghash_blocks(h: &[u8; 16], y: &mut [u8; 16], data: &[u8]) {
    for chunk in data.chunks(16) {
        for (i, &b) in chunk.iter().enumerate() { y[i] ^= b; }
        *y = gf128_mul(y, h);
    }
}

fn compute_ghash(h: &[u8; 16], aad: &[u8], cipher: &[u8]) -> [u8; 16] {
    let mut y = [0u8; 16];
    ghash_blocks(h, &mut y, aad);
    ghash_blocks(h, &mut y, cipher);
    let mut lens = [0u8; 16];
    lens[0..8].copy_from_slice(&((aad.len() as u64) * 8).to_be_bytes());
    lens[8..16].copy_from_slice(&((cipher.len() as u64) * 8).to_be_bytes());
    ghash_blocks(h, &mut y, &lens);
    y
}

fn gctr(aes: &Aes256Key, icb: &[u8; 16], data: &[u8]) -> Vec<u8> {
    let mut out = Vec::with_capacity(data.len());
    let mut cb = *icb;
    for chunk in data.chunks(16) {
        let mut ks = aes.encrypt_block(&cb);
        for (&b, &k) in chunk.iter().zip(ks.iter()) { out.push(b ^ k); }
        zeroize_bytes(&mut ks);
        let ctr = u32::from_be_bytes([cb[12], cb[13], cb[14], cb[15]]).wrapping_add(1);
        cb[12..16].copy_from_slice(&ctr.to_be_bytes());
    }
    out
}

type GcmInit = (Aes256Key, [u8; 16], [u8; 16], [u8; 16]);

fn init_gcm(key: &[u8], nonce: &[u8]) -> Option<GcmInit> {
    if key.len() != 32 || nonce.len() != 12 { return None; }
    let mut k = [0u8; 32];
    k.copy_from_slice(key);
    let aes = Aes256Key::new(&k);
    zeroize_bytes(&mut k);
    let h = aes.encrypt_block(&[0u8; 16]);
    let mut j0 = [0u8; 16];
    j0[0..12].copy_from_slice(nonce);
    j0[15] = 1;
    let mut icb = j0;
    icb[15] = 2;
    Some((aes, h, j0, icb))
}

pub fn aes_256_gcm_seal(key: &[u8], nonce: &[u8], plain: &[u8], aad: &[u8]) -> Vec<u8> {
    if let Some(sealed) = super::system_backend::try_aes_256_gcm_seal(key, nonce, plain, aad) {
        return sealed;
    }
    let Some((aes, mut h, mut j0, icb)) = init_gcm(key, nonce) else { return Vec::new(); };
    let cipher = gctr(&aes, &icb, plain);
    let s = compute_ghash(&h, aad, &cipher);
    let tag = gctr(&aes, &j0, &s);
    zeroize_bytes(&mut h);
    zeroize_bytes(&mut j0);
    let mut out = Vec::with_capacity(cipher.len() + 16);
    out.extend_from_slice(&cipher);
    out.extend_from_slice(&tag[..16]);
    out
}

pub fn aes_256_gcm_open(key: &[u8], nonce: &[u8], cipher_tag: &[u8], aad: &[u8]) -> Option<Vec<u8>> {
    if let Some(opened) = super::system_backend::try_aes_256_gcm_open(key, nonce, cipher_tag, aad) {
        return opened;
    }
    if cipher_tag.len() < 16 { return None; }
    let (aes, mut h, mut j0, icb) = init_gcm(key, nonce)?;
    let cipher_len = cipher_tag.len() - 16;
    let cipher = &cipher_tag[..cipher_len];
    let tag = &cipher_tag[cipher_len..];
    let s = compute_ghash(&h, aad, cipher);
    let expected = gctr(&aes, &j0, &s);
    zeroize_bytes(&mut h);
    zeroize_bytes(&mut j0);
    if !constant_time_eq(tag, &expected[..16]) { return None; }
    Some(gctr(&aes, &icb, cipher))
}
