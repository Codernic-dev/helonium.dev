// SPDX-License-Identifier: Apache-2.0

pub mod domain;
pub mod ports;

pub use domain::window::{Fnv1aChecksum, WindowService, extract_window, window_checksum};
pub use ports::{ChecksumPort, WindowError};

#[cfg(test)]
mod tests {
    use super::*;

    struct SumChecksum;

    impl ChecksumPort for SumChecksum {
        fn compute(&self, window: &[u8]) -> u64 {
            window.iter().map(|&b| u64::from(b)).sum()
        }
    }

    #[test]
    fn valid_full_and_partial_windows() {
        let data = b"helonium";
        let full = window_checksum(data, 0, data.len()).expect("full window should succeed");
        let part = window_checksum(data, 2, 4).expect("sub-slice should succeed");
        assert_ne!(full, 0);
        assert_ne!(part, full);
        assert_eq!(extract_window(data, 2, 4), Ok(&b"loni"[..]));
    }

    #[test]
    fn valid_empty_windows_at_bounds() {
        let data = [10_u8, 20, 30];
        let start_empty = window_checksum(&data, 0, 0).expect("start empty window");
        let end_empty = window_checksum(&data, 3, 0).expect("end empty window");
        assert_eq!(start_empty, end_empty);
        assert_eq!(window_checksum(&[], 0, 0), Ok(start_empty));
    }

    #[test]
    fn custom_port_checksum_works() {
        let hasher = SumChecksum;
        let service = WindowService::new(&hasher);
        let data = [1_u8, 2, 3, 4, 5];
        assert_eq!(service.compute_window(&data, 1, 3), Ok(9));
    }

    #[test]
    fn rejects_out_of_bounds_without_panic() {
        let data = [1_u8, 2, 3];
        assert_eq!(
            window_checksum(&data, 2, 2),
            Err(WindowError::OutOfBounds {
                offset: 2,
                len: 2,
                data_len: 3,
            })
        );
        assert_eq!(
            window_checksum(&data, 4, 0),
            Err(WindowError::OutOfBounds {
                offset: 4,
                len: 0,
                data_len: 3,
            })
        );
        assert_eq!(
            window_checksum(&[], 0, 1),
            Err(WindowError::OutOfBounds {
                offset: 0,
                len: 1,
                data_len: 0,
            })
        );
    }

    #[test]
    fn rejects_arithmetic_overflow_without_panic() {
        let data = [7_u8, 8, 9];
        assert_eq!(
            window_checksum(&data, usize::MAX, 1),
            Err(WindowError::LengthOverflow)
        );
        assert_eq!(
            window_checksum(&data, 2, usize::MAX),
            Err(WindowError::LengthOverflow)
        );
    }
}
