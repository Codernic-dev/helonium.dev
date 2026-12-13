// SPDX-License-Identifier: Apache-2.0

use core::fmt;

/// Precondition failure when validating a byte-slice window.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum WindowError {
    /// Computing `offset + len` overflowed `usize`.
    OffsetOverflow { offset: usize, len: usize },
    /// The range `offset..offset + len` exceeds `data_len`.
    OutOfBounds {
        offset: usize,
        len: usize,
        data_len: usize,
    },
}

impl fmt::Display for WindowError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match *self {
            Self::OffsetOverflow { offset, len } => {
                write!(f, "window offset {offset} + len {len} overflows usize")
            }
            Self::OutOfBounds {
                offset,
                len,
                data_len,
            } => write!(
                f,
                "window [{offset}..+{len}] exceeds slice length {data_len}"
            ),
        }
    }
}

impl std::error::Error for WindowError {}

/// Pure port for computing a 64-bit checksum over a validated byte window.
pub trait ChecksumAlgorithm {
    /// Computes a deterministic checksum for `window`.
    fn compute(&self, window: &[u8]) -> u64;
}

/// Hexagonal port for bounded slice window checksum evaluation.
pub trait WindowChecksumPort {
    /// Validates `data[offset..offset + len]` and computes its checksum.
    ///
    /// # Errors
    ///
    /// Returns [`WindowError`] if `offset + len` overflows or exceeds `data.len()`.
    fn window_checksum(&self, data: &[u8], offset: usize, len: usize) -> Result<u64, WindowError>;
}

#[cfg(test)]
mod tests {
    use super::WindowError;

    #[test]
    fn error_display_reports_bounds_only() {
        let overflow = WindowError::OffsetOverflow {
            offset: usize::MAX,
            len: 1,
        };
        let oob = WindowError::OutOfBounds {
            offset: 4,
            len: 8,
            data_len: 10,
        };

        assert!(overflow.to_string().contains("overflows usize"));
        assert!(oob.to_string().contains("exceeds slice length 10"));
    }
}
