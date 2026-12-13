// SPDX-License-Identifier: Apache-2.0

use t5_window_rs::{
    extract_window, window_checksum, ByteWindow, ChecksumAlgorithm, Fnv1a64, WindowChecksumPort,
    WindowChecksumService, WindowError,
};

struct XorChecksum;

impl ChecksumAlgorithm for XorChecksum {
    fn compute(&self, window: &[u8]) -> u64 {
        window
            .iter()
            .fold(0_u64, |acc, &byte| acc ^ u64::from(byte))
    }
}

#[test]
fn exhaustive_valid_and_oob_grid_never_panics() {
    let data = b"01234567";
    for offset in 0..=data.len() + 2 {
        for len in 0..=data.len() + 2 {
            let result = window_checksum(data, offset, len);
            if offset + len <= data.len() {
                let expected = Fnv1a64.compute(&data[offset..offset + len]);
                assert_eq!(result, Ok(expected));
            } else {
                assert_eq!(
                    result,
                    Err(WindowError::OutOfBounds {
                        offset,
                        len,
                        data_len: data.len(),
                    })
                );
            }
        }
    }
}

#[test]
fn extreme_overflow_preconditions_return_errors() {
    let empty: &[u8] = &[];
    let cases = [
        (usize::MAX, 0),
        (0, usize::MAX),
        (usize::MAX, 1),
        (1, usize::MAX),
        (usize::MAX, usize::MAX),
        (usize::MAX - 5, 6),
        (usize::MAX / 2 + 1, usize::MAX / 2 + 1),
    ];

    for (offset, len) in cases {
        let res = window_checksum(empty, offset, len);
        assert!(res.is_err());
    }
}

#[test]
fn empty_windows_at_every_valid_boundary_share_checksum() {
    let data = b"alpha-beta";
    let empty_checksum = window_checksum(&[], 0, 0);
    for offset in 0..=data.len() {
        assert_eq!(window_checksum(data, offset, 0), empty_checksum);
        assert_eq!(extract_window(data, offset, 0), Ok(&b""[..]));
    }
}

#[test]
fn byte_window_and_port_integration() {
    let data = [0x10_u8, 0x20, 0x30, 0x40];
    let win = ByteWindow::new(&data, 1, 2);
    assert!(win.is_ok());
    if let Ok(w) = win {
        assert_eq!(w.offset(), 1);
        assert_eq!(w.len(), 2);
        assert!(!w.is_empty());
        assert_eq!(w.as_slice(), &[0x20, 0x30]);
    }

    let svc = WindowChecksumService::new(XorChecksum);
    assert_eq!(svc.window_checksum(&data, 1, 2), Ok(0x20 ^ 0x30));
    assert_eq!(
        svc.window_checksum(&data, usize::MAX, 4),
        Err(WindowError::OffsetOverflow {
            offset: usize::MAX,
            len: 4,
        })
    );
}
