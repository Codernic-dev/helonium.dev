// SPDX-License-Identifier: Apache-2.0

pub mod aes256;
pub mod aes256_gcm;
pub mod argon2id;
pub mod blake2b;
pub mod chacha20_poly1305;
pub mod ed25519;
pub mod edwards25519;
pub mod fe25519;
pub mod jwt;
pub mod sha256_hmac;
pub mod sha512;
pub mod sign_passwd;
pub mod system_backend;
pub mod zeroize;

use crate::rt::bytes_store::{alloc_bytes_buf, read_bytes_buf, with_bytes_buf, with_bytes_buf_mut};
use crate::rt::containers::staging;
use crate::rt::ffi::{read_arg, slice_to_str, write_ret};
use crate::rt::store::alloc_rt_str;
use crate::rt::RtOp;

pub use aes256_gcm::{aes_256_gcm_open, aes_256_gcm_seal};
pub use chacha20_poly1305::{chacha20_open, chacha20_seal};
pub use jwt::{jwt_sign_hs256, jwt_verify_hs256};
pub use sha256_hmac::{constant_time_eq, hmac_sha256, sha256_bytes};
pub use sign_passwd::{
    derive_pubkey, password_hash, password_verify, random_bytes, sign_det, stripe_verify_signature,
    verify_det,
};

fn put_str(rets_ptr: usize, s: String) -> u64 {
    let (p, l) = alloc_rt_str(s);
    write_ret(rets_ptr, 0, p);
    write_ret(rets_ptr, 1, l);
    0
}

fn charge_len_fuel(len: usize) -> bool {
    crate::rt::plugin_sandbox::tick_fuel(1 + (len as i64 / 64)) != 0
}

fn dispatch_hash_cipher(op: u64, args_ptr: usize) -> Option<u64> {
    let a = |i: usize| read_arg(args_ptr, i);
    match op {
        x if x == RtOp::CryptoSha256 as u64 => {
            let out = with_bytes_buf(a(0), |b| {
                if !charge_len_fuel(b.len()) { return Vec::new(); }
                sha256_bytes(b).to_vec()
            }).unwrap_or_default();
            Some(alloc_bytes_buf(out))
        }
        x if x == RtOp::CryptoBlake3 as u64 => {
            let out = with_bytes_buf(a(0), |b| {
                if !charge_len_fuel(b.len()) { return Vec::new(); }
                crate::blake3::hash_bytes(b).to_vec()
            }).unwrap_or_default();
            Some(alloc_bytes_buf(out))
        }
        x if x == RtOp::CryptoHmacSha256 as u64 => {
            let (k, m) = (read_bytes_buf(a(0)), read_bytes_buf(a(1)));
            if !charge_len_fuel(k.len().saturating_add(m.len())) { return Some(0); }
            Some(alloc_bytes_buf(hmac_sha256(&k, &m).to_vec()))
        }
        x if x == RtOp::CryptoConstTimeEq as u64 => {
            let (b1, b2) = (read_bytes_buf(a(0)), read_bytes_buf(a(1)));
            if !charge_len_fuel(b1.len().min(b2.len())) { return Some(0); }
            Some(u64::from(constant_time_eq(&b1, &b2)))
        }
        x if x == RtOp::CryptoChaChaSeal as u64 => {
            let (k, n, p) = (read_bytes_buf(a(0)), read_bytes_buf(a(1)), read_bytes_buf(a(2)));
            if !charge_len_fuel(p.len()) { return Some(0); }
            Some(alloc_bytes_buf(chacha20_seal(&k, &n, &p)))
        }
        x if x == RtOp::CryptoChaChaOpen as u64 => {
            let (k, n, c) = (read_bytes_buf(a(0)), read_bytes_buf(a(1)), read_bytes_buf(a(2)));
            if !charge_len_fuel(c.len()) { return Some(0); }
            Some(alloc_bytes_buf(chacha20_open(&k, &n, &c)))
        }
        x if x == RtOp::CryptoAes256GcmSeal as u64 => {
            let (k, n, p, aad) = (read_bytes_buf(a(0)), read_bytes_buf(a(1)), read_bytes_buf(a(2)), read_bytes_buf(a(3)));
            if !charge_len_fuel(p.len().saturating_add(aad.len())) { return Some(0); }
            Some(alloc_bytes_buf(aes_256_gcm_seal(&k, &n, &p, &aad)))
        }
        x if x == RtOp::CryptoAes256GcmOpen as u64 => {
            let (k, n, c, aad) = (read_bytes_buf(a(0)), read_bytes_buf(a(1)), read_bytes_buf(a(2)), read_bytes_buf(a(3)));
            if !charge_len_fuel(c.len().saturating_add(aad.len())) { staging::stage_clear(); return Some(0); }
            if let Some(plain) = aes_256_gcm_open(&k, &n, &c, &aad) {
                staging::stage_set(&[alloc_bytes_buf(plain)]);
                Some(1)
            } else {
                staging::stage_clear();
                Some(0)
            }
        }
        x if x == RtOp::CryptoStripeVerifySig as u64 => {
            let payload = read_bytes_buf(a(0));
            let hdr = slice_to_str(a(1), a(2));
            let mut sb = crate::rt::receipt::expose_secret(a(3)).into_bytes();
            let ok = std::str::from_utf8(&sb)
                .is_ok_and(|s| stripe_verify_signature(&payload, hdr, s, a(4) as i64, a(5) as i64));
            zeroize::zeroize_bytes(&mut sb);
            Some(u64::from(ok))
        }
        x if x == RtOp::CryptoZeroizeBytes as u64 => {
            with_bytes_buf_mut(a(0), |b| zeroize::zeroize_bytes(b));
            Some(0)
        }
        _ => None,
    }
}

fn dispatch_asym(op: u64, args_ptr: usize) -> Option<u64> {
    let a = |i: usize| read_arg(args_ptr, i);
    match op {
        x if x == RtOp::CryptoDerivePub as u64 => {
            if !charge_len_fuel(512) { return Some(0); }
            Some(alloc_bytes_buf(derive_pubkey(&read_bytes_buf(a(0))).to_vec()))
        }
        x if x == RtOp::CryptoSign as u64 => {
            let (s, m) = (read_bytes_buf(a(0)), read_bytes_buf(a(1)));
            Some(alloc_bytes_buf(sign_det(&s, &m)))
        }
        x if x == RtOp::CryptoVerify as u64 => {
            let (pk, m, sg) = (read_bytes_buf(a(0)), read_bytes_buf(a(1)), read_bytes_buf(a(2)));
            Some(u64::from(verify_det(&pk, &m, &sg)))
        }
        x if x == RtOp::CryptoRandomBytes as u64 => {
            let len = (a(0) as i64).max(0) as usize;
            if !charge_len_fuel(len) || !crate::rt::plugin_sandbox::charge_memory(len) { return Some(0); }
            Some(alloc_bytes_buf(random_bytes(len)))
        }
        _ => None,
    }
}

fn dispatch_auth_strings(op: u64, args_ptr: usize, rets_ptr: usize) -> Option<u64> {
    let a = |i: usize| read_arg(args_ptr, i);
    match op {
        x if x == RtOp::CryptoPasswordHash as u64 => {
            let (pass, salt) = (slice_to_str(a(0), a(1)), read_bytes_buf(a(2)));
            Some(put_str(rets_ptr, password_hash(pass, &salt)))
        }
        x if x == RtOp::CryptoPasswordVerify as u64 => {
            let (pass, enc) = (slice_to_str(a(0), a(1)), slice_to_str(a(2), a(3)));
            Some(u64::from(password_verify(pass, enc)))
        }
        x if x == RtOp::AuthJwtSign as u64 => {
            let (claims, sec) = (slice_to_str(a(0), a(1)), crate::rt::receipt::expose_secret(a(2)));
            Some(put_str(rets_ptr, jwt_sign_hs256(claims, &sec, a(3) as i64)))
        }
        x if x == RtOp::AuthJwtVerify as u64 => {
            let (tok, sec) = (slice_to_str(a(0), a(1)), crate::rt::receipt::expose_secret(a(2)));
            Some(put_str(rets_ptr, jwt_verify_hs256(tok, &sec, a(3) as i64)))
        }
        _ => None,
    }
}

pub fn dispatch(op: u64, args_ptr: usize, rets_ptr: usize) -> u64 {
    if let Some(r) = dispatch_hash_cipher(op, args_ptr) { return r; }
    if let Some(r) = dispatch_asym(op, args_ptr) { return r; }
    if let Some(r) = dispatch_auth_strings(op, args_ptr, rets_ptr) { return r; }
    0
}
