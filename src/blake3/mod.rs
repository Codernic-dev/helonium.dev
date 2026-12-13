// SPDX-License-Identifier: Apache-2.0

//! BLAKE3-256 cryptographic hash implementation in pure Rust.

pub mod compress;
pub use compress::IV;
use compress::{compress, le_words, parent_cv, words_to_bytes, CHUNK_END, CHUNK_START, KEYED_HASH, PARENT, ROOT};

pub struct Blake3Hasher {
    key: [u32; 8],
    flags: u32,
    cv: [u32; 8],
    chunk_ctr: u64,
    buf: [u8; 64],
    buf_len: usize,
    compressed: usize,
    stack: Vec<[u32; 8]>,
}

impl Default for Blake3Hasher {
    fn default() -> Self { Self::new() }
}

impl Blake3Hasher {
    pub fn new() -> Self { Self::with_key_flags(IV, 0) }

    pub fn new_keyed(key_bytes: &[u8; 32]) -> Self {
        let mut key = [0u32; 8];
        for (i, k) in key.iter_mut().enumerate() {
            let off = i * 4;
            *k = u32::from_le_bytes([key_bytes[off], key_bytes[off + 1], key_bytes[off + 2], key_bytes[off + 3]]);
        }
        Self::with_key_flags(key, KEYED_HASH)
    }

    fn with_key_flags(key: [u32; 8], flags: u32) -> Self {
        Self { key, flags, cv: key, chunk_ctr: 0, buf: [0; 64], buf_len: 0, compressed: 0, stack: Vec::new() }
    }

    fn chunk_len(&self) -> usize { self.compressed * 64 + self.buf_len }
    fn start_flag(&self) -> u32 { if self.compressed == 0 { CHUNK_START } else { 0 } }

    fn finish_chunk(&mut self) {
        let w = le_words(&self.buf);
        let full = compress(&self.cv, &w, self.chunk_ctr, self.buf_len as u32, self.flags | self.start_flag() | CHUNK_END);
        let mut chunk_cv = [0u32; 8];
        chunk_cv.copy_from_slice(&full[..8]);
        let mut total = self.chunk_ctr + 1;
        while (total & 1) == 0 {
            if let Some(left) = self.stack.pop() { chunk_cv = parent_cv(&left, &chunk_cv, &self.key, self.flags); }
            total >>= 1;
        }
        self.stack.push(chunk_cv);
        self.cv = self.key;
        self.chunk_ctr += 1;
        self.buf = [0; 64];
        self.buf_len = 0;
        self.compressed = 0;
    }

    pub fn update(&mut self, mut input: &[u8]) {
        while !input.is_empty() {
            if self.chunk_len() == 1024 { self.finish_chunk(); }
            if self.buf_len == 64 {
                let w = le_words(&self.buf);
                let full = compress(&self.cv, &w, self.chunk_ctr, 64, self.flags | self.start_flag());
                self.cv.copy_from_slice(&full[..8]);
                self.compressed += 1;
                self.buf = [0; 64];
                self.buf_len = 0;
            }
            let take = input.len().min(64 - self.buf_len).min(1024 - self.chunk_len());
            self.buf[self.buf_len..self.buf_len + take].copy_from_slice(&input[..take]);
            self.buf_len += take;
            input = &input[take..];
        }
    }

    pub fn finalize(&self) -> [u8; 32] {
        let w = le_words(&self.buf[..self.buf_len]);
        let chunk_flags = self.flags | self.start_flag() | CHUNK_END;
        let mut digest = [0u8; 32];
        if self.stack.is_empty() {
            let full = compress(&self.cv, &w, 0, self.buf_len as u32, chunk_flags | ROOT);
            words_to_bytes(&full, &mut digest);
            return digest;
        }
        let full = compress(&self.cv, &w, self.chunk_ctr, self.buf_len as u32, chunk_flags);
        let mut cur_cv = [0u32; 8];
        cur_cv.copy_from_slice(&full[..8]);
        for left in self.stack.iter().rev().take(self.stack.len().saturating_sub(1)) {
            cur_cv = parent_cv(left, &cur_cv, &self.key, self.flags);
        }
        let mut root_block = [0u32; 16];
        root_block[..8].copy_from_slice(&self.stack[0]);
        root_block[8..].copy_from_slice(&cur_cv);
        let root_full = compress(&self.key, &root_block, 0, 64, self.flags | PARENT | ROOT);
        words_to_bytes(&root_full, &mut digest);
        digest
    }
}

pub fn hash_bytes(data: &[u8]) -> [u8; 32] {
    let mut h = Blake3Hasher::new();
    h.update(data);
    h.finalize()
}

pub fn hash_hex(data: &[u8]) -> String {
    let d = hash_bytes(data);
    let mut s = String::with_capacity(64);
    for b in d { use std::fmt::Write; let _ = write!(s, "{:02x}", b); }
    s
}

pub fn keyed_hash(key: &[u8; 32], data: &[u8]) -> [u8; 32] {
    let mut h = Blake3Hasher::new_keyed(key);
    h.update(data);
    h.finalize()
}

pub fn hash_hex_short(data: &[u8]) -> String {
    let d = hash_bytes(data);
    let mut s = String::with_capacity(16);
    for b in &d[..8] { use std::fmt::Write; let _ = write!(s, "{:02x}", b); }
    s
}

pub fn self_test() -> bool {
    hash_hex(b"") == "af1349b9f5f9a1a6a0404dea36dcc9499bcb25c9adc112b7cc9a93cae41f3262"
}
