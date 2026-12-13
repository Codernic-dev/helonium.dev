// SPDX-License-Identifier: Apache-2.0

use std::hint::black_box;
use std::sync::atomic::{compiler_fence, Ordering};

/// Overwrites sensitive byte buffers with zeros and fences against dead-store elimination.
pub fn zeroize_bytes(buf: &mut [u8]) {
    buf.fill(0);
    black_box(buf);
    compiler_fence(Ordering::SeqCst);
}

/// Deterministic constant-time-style comparison of an expected tag against a provided slice.
///
/// Always traverses all bytes of `expected` without early exit on byte mismatches.
#[must_use]
pub fn constant_time_eq(expected: &[u8], provided: &[u8]) -> bool {
    let mut diff = u8::from(expected.len() != provided.len());
    for (idx, &exp_byte) in expected.iter().enumerate() {
        let prov_byte = provided.get(idx).copied().unwrap_or(0);
        diff |= exp_byte ^ prov_byte;
    }
    black_box(diff) == 0
}

/// Encodes arbitrary bytes as lowercase hexadecimal.
#[must_use]
pub fn encode_hex(bytes: &[u8]) -> String {
    const HEX: &[u8; 16] = b"0123456789abcdef";
    let mut out = String::with_capacity(bytes.len() * 2);
    for &byte in bytes {
        out.push(HEX[usize::from(byte >> 4)] as char);
        out.push(HEX[usize::from(byte & 0x0f)] as char);
    }
    out
}

fn decode_hex_nibble(byte: u8) -> Option<u8> {
    match byte {
        b'0'..=b'9' => Some(byte - b'0'),
        b'a'..=b'f' => Some(byte - b'a' + 10),
        b'A'..=b'F' => Some(byte - b'A' + 10),
        _ => None,
    }
}

/// Parses a 64-character hex tag (with optional `sha256=` prefix) into 32 bytes.
#[must_use]
pub fn decode_hex_32(raw: &str) -> Option<[u8; 32]> {
    let trimmed = raw.strip_prefix("sha256=").unwrap_or(raw);
    let bytes = trimmed.as_bytes();
    if bytes.len() != 64 {
        return None;
    }
    let mut out = [0u8; 32];
    let (pairs, _) = bytes.as_chunks::<2>();
    for (slot, pair) in out.iter_mut().zip(pairs) {
        let hi = decode_hex_nibble(pair[0])?;
        let lo = decode_hex_nibble(pair[1])?;
        *slot = (hi << 4) | lo;
    }
    Some(out)
}
