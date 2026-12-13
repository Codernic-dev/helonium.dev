// SPDX-License-Identifier: Apache-2.0

use crate::domain::crypto::zeroize_bytes;
use crate::domain::sha256::{sha256, Sha256};

const BLOCK_SIZE: usize = 64;

fn build_padded_key(key: &[u8]) -> [u8; BLOCK_SIZE] {
    let mut block = [0u8; BLOCK_SIZE];
    if key.len() > BLOCK_SIZE {
        let hashed = sha256(key);
        block[..32].copy_from_slice(&hashed);
    } else {
        block[..key.len()].copy_from_slice(key);
    }
    block
}

fn xor_pad(key_block: &[u8; BLOCK_SIZE], pad_byte: u8) -> [u8; BLOCK_SIZE] {
    let mut out = *key_block;
    for byte in &mut out {
        *byte ^= pad_byte;
    }
    out
}

/// Computes RFC 2104 HMAC-SHA256 over a sequence of contiguous slices without allocation.
#[must_use]
pub fn hmac_sha256_parts(key: &[u8], parts: &[&[u8]]) -> [u8; 32] {
    let mut key_block = build_padded_key(key);
    let mut ipad = xor_pad(&key_block, 0x36);
    let mut opad = xor_pad(&key_block, 0x5c);

    let mut inner = Sha256::new();
    inner.update(&ipad);
    for part in parts {
        inner.update(part);
    }
    let inner_digest = inner.finalize();

    let mut outer = Sha256::new();
    outer.update(&opad);
    outer.update(&inner_digest);
    let tag = outer.finalize();

    zeroize_bytes(&mut key_block);
    zeroize_bytes(&mut ipad);
    zeroize_bytes(&mut opad);
    tag
}

/// Computes RFC 2104 HMAC-SHA256 for a single key and message slice.
#[must_use]
pub fn hmac_sha256(key: &[u8], message: &[u8]) -> [u8; 32] {
    hmac_sha256_parts(key, &[message])
}
