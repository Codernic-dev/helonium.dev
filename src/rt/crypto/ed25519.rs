// SPDX-License-Identifier: Apache-2.0

use super::edwards25519::ExtPoint;
use super::sha512::{sha512_bytes, sha512_parts};

const L_LIMBS: [u64; 4] = [
    0x5812631a5cf5d3ed, 0x14def9dea2f79cd6, 0x0000000000000000, 0x1000000000000000,
];

fn clamp_scalar(h: &[u8]) -> [u8; 32] {
    let mut s = [0u8; 32];
    s.copy_from_slice(&h[..32]);
    s[0] &= 248;
    s[31] &= 63;
    s[31] |= 64;
    s
}

fn ge_limbs(a: &[u64], b: &[u64]) -> bool {
    let mut i = b.len();
    while i > 0 {
        i -= 1;
        let av = *a.get(i).unwrap_or(&0);
        if av != b[i] { return av > b[i]; }
    }
    true
}

fn sub_limbs(a: &mut [u64], b: &[u64]) {
    let mut borrow = 0u128;
    for (i, slot) in a.iter_mut().enumerate() {
        let av = *slot as u128;
        let bv = (*b.get(i).unwrap_or(&0) as u128) + borrow;
        if av >= bv {
            *slot = (av - bv) as u64;
            borrow = 0;
        } else {
            *slot = ((1u128 << 64) + av - bv) as u64;
            borrow = 1;
        }
    }
}

fn shl_l(shift: usize) -> [u64; 9] {
    let mut out = [0u64; 9];
    let w = shift / 64;
    let b = shift % 64;
    for i in 0..4 {
        out[i + w] |= L_LIMBS[i] << b;
        if b != 0 { out[i + w + 1] |= L_LIMBS[i] >> (64 - b); }
    }
    out
}

pub fn sc_reduce64(input: &[u8; 64]) -> [u8; 32] {
    let mut r = [0u64; 9];
    for i in 0..8 {
        r[i] = u64::from_le_bytes(input[i * 8..(i + 1) * 8].try_into().unwrap_or([0; 8]));
    }
    let mut shift = 260usize;
    while shift > 0 {
        shift -= 1;
        let shifted = shl_l(shift);
        if ge_limbs(&r, &shifted) { sub_limbs(&mut r, &shifted); }
    }
    let mut out = [0u8; 32];
    for i in 0..4 { out[i * 8..(i + 1) * 8].copy_from_slice(&r[i].to_le_bytes()); }
    out
}

fn read_u32_le(b: &[u8], off: usize) -> u32 {
    u32::from_le_bytes([b[off], b[off + 1], b[off + 2], b[off + 3]])
}

fn read_u64_le(b: &[u8], off: usize) -> u64 {
    let mut out = [0u8; 8];
    out.copy_from_slice(&b[off..off + 8]);
    u64::from_le_bytes(out)
}

fn copy_arr32(b: &[u8]) -> [u8; 32] {
    let mut out = [0u8; 32];
    out.copy_from_slice(b);
    out
}

fn sc_muladd(a: &[u8; 32], b: &[u8; 32], c: &[u8; 32]) -> [u8; 32] {
    let to_u32s = |x: &[u8; 32]| -> [u128; 8] {
        std::array::from_fn(|i| read_u32_le(x, i * 4) as u128)
    };
    let (al, bl, cl) = (to_u32s(a), to_u32s(b), to_u32s(c));
    let mut prod = [0u128; 16];
    for i in 0..8 {
        for j in 0..8 { prod[i + j] += al[i] * bl[j]; }
        prod[i] += cl[i];
    }
    let mut bytes = [0u8; 64];
    let mut carry = 0u128;
    for i in 0..16 {
        let v = prod[i] + carry;
        bytes[i * 4..(i + 1) * 4].copy_from_slice(&(v as u32).to_le_bytes());
        carry = v >> 32;
    }
    sc_reduce64(&bytes)
}

pub fn sc_is_canonical(s: &[u8; 32]) -> bool {
    let limbs = [
        read_u64_le(s, 0),
        read_u64_le(s, 8),
        read_u64_le(s, 16),
        read_u64_le(s, 24),
    ];
    !ge_limbs(&limbs, &L_LIMBS)
}

pub fn keypair_from_seed(seed: &[u8; 32]) -> ([u8; 32], [u8; 32]) {
    let h = sha512_bytes(seed);
    let a = clamp_scalar(&h[..32]);
    let pubkey = ExtPoint::basepoint().scalar_mul(&a).to_bytes();
    (pubkey, *seed)
}

pub fn derive_pubkey(seed: &[u8; 32]) -> [u8; 32] {
    keypair_from_seed(seed).0
}

pub fn sign(seed: &[u8; 32], msg: &[u8]) -> [u8; 64] {
    let h = sha512_bytes(seed);
    let a = clamp_scalar(&h[..32]);
    let prefix = &h[32..64];
    let pubkey = ExtPoint::basepoint().scalar_mul(&a).to_bytes();
    let r_scalar = sc_reduce64(&sha512_parts(&[prefix, msg]));
    let r_bytes = ExtPoint::basepoint().scalar_mul(&r_scalar).to_bytes();
    let k_scalar = sc_reduce64(&sha512_parts(&[&r_bytes, &pubkey, msg]));
    let s_bytes = sc_muladd(&k_scalar, &a, &r_scalar);
    let mut sig = [0u8; 64];
    sig[..32].copy_from_slice(&r_bytes);
    sig[32..].copy_from_slice(&s_bytes);
    sig
}

pub fn verify(pubkey: &[u8], msg: &[u8], sig: &[u8]) -> bool {
    let (Ok(pk_arr), Ok(sig_arr)) = (
        <[u8; 32]>::try_from(pubkey),
        <[u8; 64]>::try_from(sig),
    ) else { return false; };
    let r_bytes = copy_arr32(&sig_arr[..32]);
    let s_bytes = copy_arr32(&sig_arr[32..]);
    if !sc_is_canonical(&s_bytes) { return false; }
    let Some(a_pt) = ExtPoint::from_bytes(&pk_arr) else { return false; };
    if a_pt.double().double().double().ct_eq(&ExtPoint::IDENTITY) { return false; }
    let Some(r_pt) = ExtPoint::from_bytes(&r_bytes) else { return false; };
    let k_scalar = sc_reduce64(&sha512_parts(&[&r_bytes, &pk_arr, msg]));
    let sb = ExtPoint::basepoint().scalar_mul(&s_bytes);
    let rhs = r_pt.add(&a_pt.scalar_mul(&k_scalar));
    sb.ct_eq(&rhs)
}
