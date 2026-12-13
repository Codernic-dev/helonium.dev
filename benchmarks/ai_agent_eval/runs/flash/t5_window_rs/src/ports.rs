// SPDX-License-Identifier: Apache-2.0

/// Errors produced when validating a slice window or computing its checksum.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum WindowError {
    /// Adding `offset` and `len` overflowed `usize`.
    LengthOverflow,
    /// The `[offset..offset + len)` range exceeds `data_len`.
    OutOfBounds {
        offset: usize,
        len: usize,
        data_len: usize,
    },
}

/// Port for deterministic byte-slice checksum algorithms.
pub trait ChecksumPort {
    /// Computes a 64-bit checksum for the provided byte window.
    fn compute(&self, window: &[u8]) -> u64;
}
