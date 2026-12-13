// SPDX-License-Identifier: Apache-2.0

use crate::domain::checksum::Fnv1a64;
use crate::domain::window::extract_window;
use crate::ports::{ChecksumAlgorithm, WindowChecksumPort, WindowError};

/// Pure domain service evaluating bounded slice window checksums via a checksum port.
#[derive(Debug, Default, Clone, Copy, PartialEq, Eq)]
pub struct WindowChecksumService<A = Fnv1a64> {
    algorithm: A,
}

impl<A> WindowChecksumService<A> {
    /// Creates a new service backed by `algorithm`.
    #[must_use]
    pub const fn new(algorithm: A) -> Self {
        Self { algorithm }
    }

    /// Returns a reference to the configured checksum algorithm.
    #[must_use]
    pub const fn algorithm(&self) -> &A {
        &self.algorithm
    }
}

impl<A: ChecksumAlgorithm> WindowChecksumPort for WindowChecksumService<A> {
    fn window_checksum(&self, data: &[u8], offset: usize, len: usize) -> Result<u64, WindowError> {
        let window = extract_window(data, offset, len)?;
        Ok(self.algorithm.compute(window))
    }
}

/// Validates `offset + len` bounds on `data` without panics and returns the window's 64-bit checksum.
///
/// # Errors
///
/// Returns [`WindowError::OffsetOverflow`] if `offset + len` overflows `usize`,
/// or [`WindowError::OutOfBounds`] if `offset + len > data.len()`.
pub fn window_checksum(data: &[u8], offset: usize, len: usize) -> Result<u64, WindowError> {
    WindowChecksumService::new(Fnv1a64).window_checksum(data, offset, len)
}

#[cfg(test)]
mod tests {
    use super::{window_checksum, WindowChecksumService};
    use crate::ports::{ChecksumAlgorithm, WindowChecksumPort, WindowError};

    struct SumBytes;

    impl ChecksumAlgorithm for SumBytes {
        fn compute(&self, window: &[u8]) -> u64 {
            window.iter().map(|&b| u64::from(b)).sum()
        }
    }

    #[test]
    fn window_checksum_matches_subslice() {
        let payload = b"header:foobar:trailer";
        let direct = window_checksum(b"foobar", 0, 6);
        let windowed = window_checksum(payload, 7, 6);
        assert_eq!(windowed, direct);
    }

    #[test]
    fn service_delegates_to_injected_algorithm() {
        let svc = WindowChecksumService::new(SumBytes);
        let _ = svc.algorithm();
        assert_eq!(svc.window_checksum(&[10, 20, 30, 40], 1, 2), Ok(50));
        assert_eq!(
            svc.window_checksum(&[10, 20], 1, 5),
            Err(WindowError::OutOfBounds {
                offset: 1,
                len: 5,
                data_len: 2,
            })
        );
    }
}
