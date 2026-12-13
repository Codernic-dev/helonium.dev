// SPDX-License-Identifier: Apache-2.0

use std::sync::OnceLock;
use super::fe25519::Fe;

#[derive(Clone, Copy, Debug)]
pub struct ExtPoint {
    pub x: Fe,
    pub y: Fe,
    pub z: Fe,
    pub t: Fe,
}

struct CurveConsts {
    d: Fe,
    d2: Fe,
    sqrt_m1: Fe,
    base: ExtPoint,
}

static CONSTS: OnceLock<CurveConsts> = OnceLock::new();

fn consts() -> &'static CurveConsts {
    CONSTS.get_or_init(|| {
        let d = Fe::ZERO.sub(&Fe::from_u64(121665)).mul(&Fe::from_u64(121666).inv());
        let d2 = d.add(&d);
        let two = Fe::from_u64(2);
        let sqrt_m1 = two.pow22523().square().mul(&two);
        let by = Fe::from_u64(4).mul(&Fe::from_u64(5).inv());
        let u = by.square().sub(&Fe::ONE);
        let v = d.mul(&by.square()).add(&Fe::ONE);
        let mut bx = recover_x(&u, &v, &sqrt_m1).unwrap_or(Fe::ZERO);
        if bx.parity_bit() != 0 { bx = bx.neg(); }
        let base = ExtPoint { x: bx, y: by, z: Fe::ONE, t: bx.mul(&by) };
        CurveConsts { d, d2, sqrt_m1, base }
    })
}

fn recover_x(u: &Fe, v: &Fe, sqrt_m1: &Fe) -> Option<Fe> {
    let v2 = v.square();
    let v3 = v2.mul(v);
    let uv3 = u.mul(&v3);
    let uv7 = uv3.mul(&v2.square());
    let mut x = uv3.mul(&uv7.pow22523());
    let vx2 = v.mul(&x.square());
    if vx2.ct_eq(u) {
        return Some(x);
    }
    if vx2.ct_eq(&u.neg()) {
        x = x.mul(sqrt_m1);
        return Some(x);
    }
    None
}

impl ExtPoint {
    pub const IDENTITY: Self = Self { x: Fe::ZERO, y: Fe::ONE, z: Fe::ONE, t: Fe::ZERO };

    pub fn basepoint() -> Self { consts().base }

    pub fn ct_select(a: &Self, b: &Self, pick_b: u8) -> Self {
        Self {
            x: Fe::ct_select(&a.x, &b.x, pick_b),
            y: Fe::ct_select(&a.y, &b.y, pick_b),
            z: Fe::ct_select(&a.z, &b.z, pick_b),
            t: Fe::ct_select(&a.t, &b.t, pick_b),
        }
    }

    pub fn add(&self, q: &Self) -> Self {
        let a = self.y.sub(&self.x).mul(&q.y.sub(&q.x));
        let b = self.y.add(&self.x).mul(&q.y.add(&q.x));
        let c = self.t.mul(&consts().d2).mul(&q.t);
        let d = self.z.add(&self.z).mul(&q.z);
        let e = b.sub(&a);
        let f = d.sub(&c);
        let g = d.add(&c);
        let h = b.add(&a);
        Self { x: e.mul(&f), y: g.mul(&h), z: f.mul(&g), t: e.mul(&h) }
    }

    pub fn double(&self) -> Self {
        let a = self.x.square();
        let b = self.y.square();
        let c = self.z.square();
        let c2 = c.add(&c);
        let d = a.neg();
        let e = self.x.add(&self.y).square().sub(&a).sub(&b);
        let g = d.add(&b);
        let f = g.sub(&c2);
        let h = d.sub(&b);
        Self { x: e.mul(&f), y: g.mul(&h), z: f.mul(&g), t: e.mul(&h) }
    }

    pub fn scalar_mul(&self, s: &[u8; 32]) -> Self {
        let mut table = [Self::IDENTITY; 16];
        for i in 1..16 {
            table[i] = if i % 2 == 0 { table[i / 2].double() } else { table[i - 1].add(self) };
        }
        let mut acc = Self::IDENTITY;
        for byte in s.iter().rev() {
            for shift in [4u8, 0u8] {
                acc = acc.double().double().double().double();
                let nib = (byte >> shift) & 0x0F;
                let mut picked = Self::IDENTITY;
                for (j, entry) in table.iter().enumerate() {
                    let eq = u8::from(j as u8 == nib);
                    picked = Self::ct_select(&picked, entry, eq);
                }
                acc = acc.add(&picked);
            }
        }
        acc
    }

    pub fn to_bytes(&self) -> [u8; 32] {
        let zi = self.z.inv();
        let x = self.x.mul(&zi);
        let y = self.y.mul(&zi);
        let mut out = y.to_bytes();
        out[31] |= x.parity_bit() << 7;
        out
    }

    pub fn from_bytes(bytes: &[u8; 32]) -> Option<Self> {
        let sign_x = bytes[31] >> 7;
        let y = Fe::from_bytes_canonical(bytes, true)?;
        let c = consts();
        let u = y.square().sub(&Fe::ONE);
        let v = c.d.mul(&y.square()).add(&Fe::ONE);
        let mut x = recover_x(&u, &v, &c.sqrt_m1)?;
        if x.is_zero() && sign_x == 1 { return None; }
        if x.parity_bit() != sign_x { x = x.neg(); }
        Some(Self { x, y, z: Fe::ONE, t: x.mul(&y) })
    }

    pub fn ct_eq(&self, q: &Self) -> bool {
        let lhs_x = self.x.mul(&q.z);
        let rhs_x = q.x.mul(&self.z);
        let lhs_y = self.y.mul(&q.z);
        let rhs_y = q.y.mul(&self.z);
        lhs_x.ct_eq(&rhs_x) && lhs_y.ct_eq(&rhs_y)
    }
}
