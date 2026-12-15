// SPDX-License-Identifier: Apache-2.0

use std::collections::{HashMap, HashSet};
use std::hash::{BuildHasher, Hasher};

#[derive(Clone, Copy, Default)]
pub struct FxBuildHasher;

pub struct FxHasher(u64);

impl FxHasher {
    const K: u64 = 0x517cc1b727220a95;

    #[inline]
    fn add(&mut self, word: u64) {
        self.0 = (self.0.rotate_left(5) ^ word).wrapping_mul(Self::K);
    }
}

impl Hasher for FxHasher {
    #[inline]
    fn finish(&self) -> u64 { self.0 }

    #[inline]
    fn write(&mut self, bytes: &[u8]) {
        let mut i = 0;
        while i + 8 <= bytes.len() {
            self.add(u64::from_ne_bytes(bytes[i..i + 8].try_into().unwrap_or([0; 8])));
            i += 8;
        }
        if i + 4 <= bytes.len() {
            self.add(u64::from(u32::from_ne_bytes(bytes[i..i + 4].try_into().unwrap_or([0; 4]))));
            i += 4;
        }
        while i < bytes.len() {
            self.add(u64::from(bytes[i]));
            i += 1;
        }
    }

    #[inline]
    fn write_u8(&mut self, i: u8) { self.add(u64::from(i)); }
    #[inline]
    fn write_u32(&mut self, i: u32) { self.add(u64::from(i)); }
    #[inline]
    fn write_u64(&mut self, i: u64) { self.add(i); }
    #[inline]
    fn write_usize(&mut self, i: usize) { self.add(i as u64); }
    #[inline]
    fn write_i32(&mut self, i: i32) { self.add(i as u64); }
    #[inline]
    fn write_i64(&mut self, i: i64) { self.add(i as u64); }
}

impl BuildHasher for FxBuildHasher {
    type Hasher = FxHasher;
    #[inline]
    fn build_hasher(&self) -> FxHasher { FxHasher(0) }
}

pub type FastMap<K, V> = HashMap<K, V, FxBuildHasher>;
pub type FastSet<T> = HashSet<T, FxBuildHasher>;
