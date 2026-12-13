// SPDX-License-Identifier: Apache-2.0

use crate::ports::{ChecksumPort, WindowError};

const FNV_OFFSET_BASIS: u64 = 0xcbf2_9ce4_8422_2325;
const FNV_PRIME: u64 = 0x0100_0000_01b3;

/// Pure 64-bit FNV-1a checksum implementation.
#[derive(Debug, Clone, Copy, Default)]
pub struct Fnv1aChecksum;

impl ChecksumPort for Fnv1aChecksum {
    fn compute(&self, window: &[u8]) -> u64 {
        let mut hash = FNV_OFFSET_BASIS;
        for &byte in window {
            hash ^= u64::from(byte);
            hash = hash.wrapping_mul(FNV_PRIME);
        }
        hash
    }
}

/// Pure domain service that validates slice windows and delegates checksums.
#[derive(Debug)]
pub struct WindowService<'a, C: ChecksumPort> {
    checksum: &'a C,
}

impl<'a, C: ChecksumPort> WindowService<'a, C> {
    /// Creates a new service backed by the supplied checksum port.
    pub fn new(checksum: &'a C) -> Self {
        Self { checksum }
    }

    /// Validates `[offset..offset + len)` and returns its checksum.
    pub fn compute_window(
        &self,
        data: &[u8],
        offset: usize,
        len: usize,
    ) -> Result<u64, WindowError> {
        let window = extract_window(data, offset, len)?;
        Ok(self.checksum.compute(window))
    }
}

/// Extracts `data[offset..offset + len]` without panicking on invalid bounds.
pub fn extract_window(data: &[u8], offset: usize, len: usize) -> Result<&[u8], WindowError> {
    let end = offset.checked_add(len).ok_or(WindowError::LengthOverflow)?;
    data.get(offset..end).ok_or(WindowError::OutOfBounds {
        offset,
        len,
        data_len: data.len(),
    })
}

/// Computes a bounded 64-bit FNV-1a checksum over `data[offset..offset + len]`.
pub fn window_checksum(data: &[u8], offset: usize, len: usize) -> Result<u64, WindowError> {
    let hasher = Fnv1aChecksum;
    let service = WindowService::new(&hasher);
    service.compute_window(data, offset, len)
}
