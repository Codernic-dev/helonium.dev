// SPDX-License-Identifier: Apache-2.0

use crate::ports::ChecksumAlgorithm;

const FNV1A_64_OFFSET_BASIS: u64 = 0xcbf2_9ce4_8422_2325;
const FNV1A_64_PRIME: u64 = 0x0100_0000_01b3;

/// Pure 64-bit FNV-1a checksum implementation.
#[derive(Debug, Default, Clone, Copy, PartialEq, Eq)]
pub struct Fnv1a64;

impl ChecksumAlgorithm for Fnv1a64 {
    fn compute(&self, window: &[u8]) -> u64 {
        window.iter().fold(FNV1A_64_OFFSET_BASIS, |acc, &byte| {
            (acc ^ u64::from(byte)).wrapping_mul(FNV1A_64_PRIME)
        })
    }
}

#[cfg(test)]
mod tests {
    use super::{Fnv1a64, FNV1A_64_OFFSET_BASIS};
    use crate::ports::ChecksumAlgorithm;

    #[test]
    fn known_fnv1a_64_vectors() {
        let hasher = Fnv1a64;
        assert_eq!(hasher.compute(b""), FNV1A_64_OFFSET_BASIS);
        assert_eq!(hasher.compute(b"a"), 0xaf63_dc4c_8601_ec8c);
        assert_eq!(hasher.compute(b"foobar"), 0x8594_4171_f739_67e8);
    }

    #[test]
    fn distinguishes_order_and_zero_bytes() {
        let hasher = Fnv1a64;
        assert_ne!(hasher.compute(&[1, 2]), hasher.compute(&[2, 1]));
        assert_ne!(hasher.compute(&[0]), hasher.compute(&[]));
        assert_ne!(hasher.compute(&[0]), hasher.compute(&[0, 0]));
    }
}
