// SPDX-License-Identifier: Apache-2.0

use super::sym::{Sym, WellKnownSyms};

pub struct Interner {
    bytes: Vec<u8>,
    ranges: Vec<(u32, u32)>,
    hashes: Vec<u64>,
    buckets: Vec<u32>,
    pub kw: WellKnownSyms,
}

impl Interner {
    pub fn with_capacity(est_symbols: usize) -> Self {
        let cap = est_symbols.next_power_of_two().max(128) * 2;
        let mut this = Self {
            bytes: Vec::with_capacity(est_symbols * 8),
            ranges: Vec::with_capacity(est_symbols),
            hashes: Vec::with_capacity(est_symbols),
            buckets: vec![0; cap],
            kw: WellKnownSyms::default(),
        };
        this.kw = WellKnownSyms::init(&mut this);
        this
    }

    #[inline]
    fn fnv1a(s: &[u8]) -> u64 {
        let mut h: u64 = 0xcbf29ce484222325;
        for &b in s {
            h ^= b as u64;
            h = h.wrapping_mul(0x100000001b3);
        }
        h
    }

    pub fn intern(&mut self, s: &str) -> Sym {
        let b = s.as_bytes();
        let hash = Self::fnv1a(b);
        if (self.ranges.len() + 1) * 10 >= self.buckets.len() * 7 {
            self.rehash();
        }
        let mask = self.buckets.len() - 1;
        let mut idx = (hash as usize) & mask;
        let total = self.buckets.len();
        for _ in 0..total {
            let entry = self.buckets[idx];
            if entry == 0 {
                let sym_id = self.ranges.len() as u32;
                let start = self.bytes.len() as u32;
                self.bytes.extend_from_slice(b);
                let end = self.bytes.len() as u32;
                self.ranges.push((start, end));
                self.hashes.push(hash);
                self.buckets[idx] = sym_id + 1;
                return Sym(sym_id);
            }
            let cand = (entry - 1) as usize;
            if self.hashes[cand] == hash {
                let (st, en) = self.ranges[cand];
                if &self.bytes[st as usize..en as usize] == b {
                    return Sym(cand as u32);
                }
            }
            idx = (idx + 1) & mask;
        }
        Sym(0)
    }

    #[inline]
    pub fn resolve(&self, sym: Sym) -> &str {
        let idx = sym.0 as usize;
        let Some(&(st, en)) = self.ranges.get(idx) else {
            return "";
        };
        let start = st as usize;
        let end = (en as usize).min(self.bytes.len());
        if start >= end {
            return "";
        }
        std::str::from_utf8(&self.bytes[start..end]).unwrap_or_default()
    }

    fn rehash(&mut self) {
        let new_cap = self.buckets.len() * 2;
        self.buckets.clear();
        self.buckets.resize(new_cap, 0);
        let mask = new_cap - 1;
        for (i, &h) in self.hashes.iter().enumerate() {
            let mut idx = (h as usize) & mask;
            while self.buckets[idx] != 0 {
                idx = (idx + 1) & mask;
            }
            self.buckets[idx] = (i as u32) + 1;
        }
    }
}
