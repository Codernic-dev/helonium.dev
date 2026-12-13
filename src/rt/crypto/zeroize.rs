// SPDX-License-Identifier: Apache-2.0

use std::hint::black_box;
use std::sync::atomic::{compiler_fence, Ordering};

pub fn zeroize_bytes(buf: &mut [u8]) {
    buf.fill(0);
    let _ = black_box(buf.as_ptr());
    compiler_fence(Ordering::SeqCst);
}

pub fn zeroize_u32(buf: &mut [u32]) {
    buf.fill(0);
    let _ = black_box(buf.as_ptr());
    compiler_fence(Ordering::SeqCst);
}

pub fn zeroize_u64(buf: &mut [u64]) {
    buf.fill(0);
    let _ = black_box(buf.as_ptr());
    compiler_fence(Ordering::SeqCst);
}

pub struct ZeroizingBytes(pub Vec<u8>);

impl Drop for ZeroizingBytes {
    fn drop(&mut self) {
        zeroize_bytes(&mut self.0);
    }
}
