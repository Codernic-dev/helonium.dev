// SPDX-License-Identifier: Apache-2.0

const M51: u64 = (1u64 << 51) - 1;
const FOUR_P: [u64; 5] = [
    (4u64 << 51) - 76, (4u64 << 51) - 4, (4u64 << 51) - 4,
    (4u64 << 51) - 4, (4u64 << 51) - 4,
];

#[derive(Clone, Copy, Debug)]
pub struct Fe(pub [u64; 5]);

impl Fe {
    pub const ZERO: Self = Self([0, 0, 0, 0, 0]);
    pub const ONE: Self = Self([1, 0, 0, 0, 0]);

    pub fn from_u64(v: u64) -> Self {
        Self([v & M51, v >> 51, 0, 0, 0])
    }

    pub fn carry_u64(mut h: [u64; 5]) -> Self {
        for i in 0..4 {
            let c = h[i] >> 51;
            h[i] &= M51;
            h[i + 1] += c;
        }
        let c4 = h[4] >> 51;
        h[4] &= M51;
        h[0] += c4 * 19;
        let c0 = h[0] >> 51;
        h[0] &= M51;
        h[1] += c0;
        Self(h)
    }

    pub fn add(&self, rhs: &Self) -> Self {
        let mut s = [0u64; 5];
        for (i, slot) in s.iter_mut().enumerate() { *slot = self.0[i] + rhs.0[i]; }
        Self::carry_u64(s)
    }

    pub fn sub(&self, rhs: &Self) -> Self {
        let mut s = [0u64; 5];
        for i in 0..5 { s[i] = (self.0[i] + FOUR_P[i]) - rhs.0[i]; }
        Self::carry_u64(s)
    }

    pub fn neg(&self) -> Self { Self::ZERO.sub(self) }

    pub fn mul(&self, rhs: &Self) -> Self {
        let (a, b) = (&self.0, &rhs.0);
        let m = |x: u64, y: u64| (x as u128) * (y as u128);
        let b19 = [0, b[1] * 19, b[2] * 19, b[3] * 19, b[4] * 19];
        let c0 = m(a[0], b[0]) + m(a[1], b19[4]) + m(a[2], b19[3]) + m(a[3], b19[2]) + m(a[4], b19[1]);
        let c1 = m(a[0], b[1]) + m(a[1], b[0]) + m(a[2], b19[4]) + m(a[3], b19[3]) + m(a[4], b19[2]);
        let c2 = m(a[0], b[2]) + m(a[1], b[1]) + m(a[2], b[0]) + m(a[3], b19[4]) + m(a[4], b19[3]);
        let c3 = m(a[0], b[3]) + m(a[1], b[2]) + m(a[2], b[1]) + m(a[3], b[0]) + m(a[4], b19[4]);
        let c4 = m(a[0], b[4]) + m(a[1], b[3]) + m(a[2], b[2]) + m(a[3], b[1]) + m(a[4], b[0]);
        reduce_128([c0, c1, c2, c3, c4])
    }

    pub fn square(&self) -> Self { self.mul(self) }

    pub fn sq_n(&self, n: usize) -> Self {
        let mut t = *self;
        for _ in 0..n { t = t.square(); }
        t
    }

    pub fn pow22523(&self) -> Self {
        let t0 = self.square();
        let t1 = t0.sq_n(2);
        let t2 = self.mul(&t1);
        let t3 = t0.mul(&t2);
        let t4 = t3.square().mul(&t2);
        let t5 = t4.sq_n(5).mul(&t4);
        let t6 = t5.sq_n(10).mul(&t5);
        let t7 = t6.sq_n(20).mul(&t6).sq_n(10).mul(&t5);
        let t8 = t7.sq_n(50).mul(&t7);
        let t9 = t8.sq_n(100).mul(&t8).sq_n(50).mul(&t7);
        t9.sq_n(2).mul(self)
    }

    pub fn inv(&self) -> Self {
        let t0 = self.square();
        let t1 = t0.sq_n(2);
        let t2 = self.mul(&t1);
        let t3 = t0.mul(&t2);
        let t4 = t3.square().mul(&t2);
        let t5 = t4.sq_n(5).mul(&t4);
        let t6 = t5.sq_n(10).mul(&t5);
        let t7 = t6.sq_n(20).mul(&t6).sq_n(10).mul(&t5);
        let t8 = t7.sq_n(50).mul(&t7);
        let t9 = t8.sq_n(100).mul(&t8).sq_n(50).mul(&t7);
        t9.sq_n(5).mul(&t3)
    }

    pub fn to_bytes(&self) -> [u8; 32] {
        let t = canonical_limbs(self.0);
        let w0 = t[0] | (t[1] << 51);
        let w1 = (t[1] >> 13) | (t[2] << 38);
        let w2 = (t[2] >> 26) | (t[3] << 25);
        let w3 = (t[3] >> 39) | (t[4] << 12);
        let mut out = [0u8; 32];
        out[0..8].copy_from_slice(&w0.to_le_bytes());
        out[8..16].copy_from_slice(&w1.to_le_bytes());
        out[16..24].copy_from_slice(&w2.to_le_bytes());
        out[24..32].copy_from_slice(&w3.to_le_bytes());
        out
    }

    pub fn from_bytes_canonical(bytes: &[u8; 32], clear_high: bool) -> Option<Self> {
        let mut raw = *bytes;
        if clear_high { raw[31] &= 0x7F; }
        let w0 = u64::from_le_bytes(raw[0..8].try_into().ok()?);
        let w1 = u64::from_le_bytes(raw[8..16].try_into().ok()?);
        let w2 = u64::from_le_bytes(raw[16..24].try_into().ok()?);
        let w3 = u64::from_le_bytes(raw[24..32].try_into().ok()?);
        let limbs = [
            w0 & M51,
            ((w0 >> 51) | (w1 << 13)) & M51,
            ((w1 >> 38) | (w2 << 26)) & M51,
            ((w2 >> 25) | (w3 << 39)) & M51,
            (w3 >> 12) & M51,
        ];
        if ((limbs[0] >= M51 - 18) && limbs[1..5].iter().all(|&x| x == M51)) || (w3 >> 63) != 0 {
            return None;
        }
        Some(Self(limbs))
    }

    pub fn ct_eq(&self, rhs: &Self) -> bool {
        let a = self.to_bytes();
        let b = rhs.to_bytes();
        let mut diff = 0u8;
        for i in 0..32 { diff |= a[i] ^ b[i]; }
        diff == 0
    }

    pub fn ct_select(a: &Self, b: &Self, pick_b: u8) -> Self {
        let mask = 0u64.wrapping_sub((pick_b & 1) as u64);
        let mut out = [0u64; 5];
        for (i, slot) in out.iter_mut().enumerate() { *slot = a.0[i] ^ (mask & (a.0[i] ^ b.0[i])); }
        Self(out)
    }

    pub fn is_zero(&self) -> bool { self.to_bytes().iter().all(|&b| b == 0) }
    pub fn parity_bit(&self) -> u8 { self.to_bytes()[0] & 1 }
}

fn reduce_128(mut c: [u128; 5]) -> Fe {
    for i in 0..4 {
        c[i + 1] += c[i] >> 51;
        c[i] &= M51 as u128;
    }
    c[0] += (c[4] >> 51) * 19;
    c[4] &= M51 as u128;
    let mut r = [c[0] as u64, c[1] as u64, c[2] as u64, c[3] as u64, c[4] as u64];
    r[1] += r[0] >> 51;
    r[0] &= M51;
    Fe::carry_u64(r)
}

fn canonical_limbs(h: [u64; 5]) -> [u64; 5] {
    let mut t = Fe::carry_u64(Fe::carry_u64(h).0).0;
    let mut q = (t[0] + 19) >> 51;
    for limb in &t[1..5] { q = (*limb + q) >> 51; }
    t[0] += 19 * q;
    for i in 0..4 {
        let c = t[i] >> 51;
        t[i] &= M51;
        t[i + 1] += c;
    }
    t[4] &= M51;
    t
}
