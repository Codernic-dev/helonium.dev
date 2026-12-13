// SPDX-License-Identifier: Apache-2.0

use crate::ports::WindowError;

/// Validated non-panicking view into a sub-slice of a byte buffer.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ByteWindow<'a> {
    slice: &'a [u8],
    offset: usize,
}

impl<'a> ByteWindow<'a> {
    /// Constructs a [`ByteWindow`] covering `data[offset..offset + len]`.
    ///
    /// # Errors
    ///
    /// Returns [`WindowError::OffsetOverflow`] if `offset + len` overflows `usize`,
    /// or [`WindowError::OutOfBounds`] if the window exceeds `data.len()`.
    pub fn new(data: &'a [u8], offset: usize, len: usize) -> Result<Self, WindowError> {
        let slice = extract_window(data, offset, len)?;
        Ok(Self { slice, offset })
    }

    /// Returns the validated byte slice.
    #[must_use]
    pub const fn as_slice(&self) -> &'a [u8] {
        self.slice
    }

    /// Returns the starting offset of the window in the original buffer.
    #[must_use]
    pub const fn offset(&self) -> usize {
        self.offset
    }

    /// Returns the length of the window in bytes.
    #[must_use]
    pub const fn len(&self) -> usize {
        self.slice.len()
    }

    /// Returns `true` when the window contains zero bytes.
    #[must_use]
    pub const fn is_empty(&self) -> bool {
        self.slice.is_empty()
    }
}

/// Validates `offset + len <= data.len()` without overflow or panics and returns the sub-slice.
///
/// # Errors
///
/// Returns [`WindowError::OffsetOverflow`] if `offset + len` overflows `usize`,
/// or [`WindowError::OutOfBounds`] if `offset + len > data.len()`.
pub fn extract_window(data: &[u8], offset: usize, len: usize) -> Result<&[u8], WindowError> {
    let end = offset
        .checked_add(len)
        .ok_or(WindowError::OffsetOverflow { offset, len })?;
    data.get(offset..end).ok_or(WindowError::OutOfBounds {
        offset,
        len,
        data_len: data.len(),
    })
}

#[cfg(test)]
mod tests {
    use super::{extract_window, ByteWindow};
    use crate::ports::WindowError;

    #[test]
    fn valid_windows_succeed() {
        let data = b"abcdef";
        assert_eq!(extract_window(data, 0, 6), Ok(&b"abcdef"[..]));
        assert_eq!(extract_window(data, 2, 3), Ok(&b"cde"[..]));
        assert_eq!(extract_window(data, 6, 0), Ok(&b""[..]));
        assert_eq!(extract_window(&[], 0, 0), Ok(&b""[..]));
    }

    #[test]
    fn byte_window_accessors_match() {
        let data = b"helonium";
        let win = ByteWindow::new(data, 2, 4);
        assert_eq!(
            win.map(|w| (w.offset(), w.len(), w.is_empty(), w.as_slice())),
            Ok((2, 4, false, &b"loni"[..]))
        );

        let empty = ByteWindow::new(data, 8, 0);
        assert_eq!(
            empty.map(|w| (w.offset(), w.len(), w.is_empty())),
            Ok((8, 0, true))
        );
    }

    #[test]
    fn out_of_bounds_returns_error() {
        let data = b"abc";
        assert_eq!(
            extract_window(data, 2, 2),
            Err(WindowError::OutOfBounds {
                offset: 2,
                len: 2,
                data_len: 3,
            })
        );
        assert_eq!(
            extract_window(data, 4, 0),
            Err(WindowError::OutOfBounds {
                offset: 4,
                len: 0,
                data_len: 3,
            })
        );
    }

    #[test]
    fn arithmetic_overflow_returns_error_without_panic() {
        let data = b"xyz";
        let cases = [
            (usize::MAX, 1),
            (1, usize::MAX),
            (usize::MAX, usize::MAX),
            (usize::MAX / 2 + 1, usize::MAX / 2 + 1),
        ];

        for (offset, len) in cases {
            assert_eq!(
                extract_window(data, offset, len),
                Err(WindowError::OffsetOverflow { offset, len })
            );
        }
    }
}
