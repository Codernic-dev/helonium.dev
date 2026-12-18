// SPDX-License-Identifier: Apache-2.0

use std::ptr::from_mut;
use std::sync::OnceLock;
use crate::rt::gpu::dynlib::DynLib;

const EVP_CTRL_GCM_GET_TAG: u64 = 0x10;
const EVP_CTRL_GCM_SET_TAG: u64 = 0x11;
static LIBCRYPTO: OnceLock<Option<DynLib>> = OnceLock::new();

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum CryptoBackend {
    Builtin,
    SystemOpenSsl,
}

pub fn active_backend() -> CryptoBackend {
    if is_fips_strict() { return CryptoBackend::SystemOpenSsl; }
    if let Ok(v) = std::env::var("HELO_CRYPTO_BACKEND") {
        let low = v.trim().to_ascii_lowercase();
        if low == "system" || low == "openssl" {
            return CryptoBackend::SystemOpenSsl;
        }
    }
    CryptoBackend::Builtin
}

pub fn is_fips_strict() -> bool {
    std::env::var("HELO_CRYPTO_FIPS_STRICT").ok().as_deref() == Some("1")
}

fn libcrypto() -> Option<&'static DynLib> {
    LIBCRYPTO.get_or_init(|| {
        #[cfg(target_os = "linux")]
        let cands = &["libcrypto.so.4", "libcrypto.so.3", "libcrypto.so.1.1", "libcrypto.so"];
        #[cfg(target_os = "macos")]
        let cands = &[
            "libcrypto.3.dylib",
            "libcrypto.4.dylib",
            "/opt/homebrew/opt/openssl@3/lib/libcrypto.3.dylib",
            "/usr/local/opt/openssl@3/lib/libcrypto.3.dylib",
            "libcrypto.dylib",
            "/usr/lib/libcrypto.dylib",
        ];
        #[cfg(not(any(target_os = "linux", target_os = "macos")))]
        let cands: &[&str] = &[];
        DynLib::open_any(cands)
    }).as_ref()
}

fn require_lib() -> Option<&'static DynLib> {
    if active_backend() != CryptoBackend::SystemOpenSsl { return None; }
    let lib = libcrypto();
    if lib.is_none() && is_fips_strict() {
        panic!("HELO_CRYPTO_FIPS_STRICT=1: failed to load system libcrypto");
    }
    lib
}

struct MdCtx<'a>(&'a DynLib, u64);
impl Drop for MdCtx<'_> {
    fn drop(&mut self) { let _ = self.0.call("EVP_MD_CTX_free", &[self.1]); }
}

struct CipherCtx<'a>(&'a DynLib, u64);
impl Drop for CipherCtx<'_> {
    fn drop(&mut self) { let _ = self.0.call("EVP_CIPHER_CTX_free", &[self.1]); }
}

fn slice_ptr(buf: &[u8], dummy: &[u8; 1]) -> u64 {
    if buf.is_empty() { dummy.as_ptr() as u64 } else { buf.as_ptr() as u64 }
}

fn ok_int(res: Result<u64, String>) -> bool {
    res.map(|v| (v as i32) == 1).unwrap_or(false)
}

pub fn try_sha256(data: &[u8]) -> Option<[u8; 32]> {
    let lib = require_lib()?;
    let md = lib.call("EVP_sha256", &[]).ok().filter(|&p| p != 0)?;
    let raw = lib.call("EVP_MD_CTX_new", &[]).ok().filter(|&p| p != 0)?;
    let ctx = MdCtx(lib, raw);
    let mut out = [0u8; 32];
    let mut out_len = 0u32;
    let dummy = [0u8; 1];
    let ok = ok_int(lib.call("EVP_DigestInit_ex", &[ctx.1, md, 0]))
        && ok_int(lib.call("EVP_DigestUpdate", &[ctx.1, slice_ptr(data, &dummy), data.len() as u64]))
        && ok_int(lib.call("EVP_DigestFinal_ex", &[ctx.1, out.as_mut_ptr() as u64, from_mut(&mut out_len) as u64]));
    if ok && out_len == 32 { Some(out) } else if is_fips_strict() {
        panic!("HELO_CRYPTO_FIPS_STRICT=1: EVP_sha256 failed")
    } else { None }
}

pub fn try_hmac_sha256(key: &[u8], msg: &[u8]) -> Option<[u8; 32]> {
    let lib = require_lib()?;
    if key.len() > i32::MAX as usize { return None; }
    let md = lib.call("EVP_sha256", &[]).ok().filter(|&p| p != 0)?;
    let mut out = [0u8; 32];
    let mut out_len = 0u32;
    let dummy = [0u8; 1];
    let res = lib.call("HMAC", &[
        md,
        slice_ptr(key, &dummy),
        key.len() as u32 as u64,
        slice_ptr(msg, &dummy),
        msg.len() as u64,
        out.as_mut_ptr() as u64,
        from_mut(&mut out_len) as u64,
    ]);
    if res.ok().filter(|&p| p != 0).is_some() && out_len == 32 {
        Some(out)
    } else if is_fips_strict() {
        panic!("HELO_CRYPTO_FIPS_STRICT=1: system HMAC-SHA256 failed")
    } else { None }
}

pub fn try_aes_256_gcm_seal(key: &[u8], nonce: &[u8], plain: &[u8], aad: &[u8]) -> Option<Vec<u8>> {
    let lib = require_lib()?;
    if key.len() != 32 || nonce.len() != 12 || plain.len() > i32::MAX as usize || aad.len() > i32::MAX as usize {
        return None;
    }
    let cipher = lib.call("EVP_aes_256_gcm", &[]).ok().filter(|&p| p != 0)?;
    let raw = lib.call("EVP_CIPHER_CTX_new", &[]).ok().filter(|&p| p != 0)?;
    let ctx = CipherCtx(lib, raw);
    let mut out = vec![0u8; plain.len() + 16];
    let (mut outl, mut finl, mut aadl) = (0i32, 0i32, 0i32);
    let dummy = [0u8; 1];
    let ok = ok_int(lib.call("EVP_EncryptInit_ex", &[ctx.1, cipher, 0, key.as_ptr() as u64, nonce.as_ptr() as u64]))
        && (aad.is_empty() || ok_int(lib.call("EVP_EncryptUpdate", &[ctx.1, 0, from_mut(&mut aadl) as u64, aad.as_ptr() as u64, aad.len() as u32 as u64])))
        && (plain.is_empty() || ok_int(lib.call("EVP_EncryptUpdate", &[ctx.1, out.as_mut_ptr() as u64, from_mut(&mut outl) as u64, slice_ptr(plain, &dummy), plain.len() as u32 as u64])))
        && ok_int(lib.call("EVP_EncryptFinal_ex", &[ctx.1, out[outl as usize..].as_mut_ptr() as u64, from_mut(&mut finl) as u64]))
        && ok_int(lib.call("EVP_CIPHER_CTX_ctrl", &[ctx.1, EVP_CTRL_GCM_GET_TAG, 16, out[plain.len()..].as_mut_ptr() as u64]));
    if ok && (outl + finl) as usize == plain.len() { Some(out) } else if is_fips_strict() {
        panic!("HELO_CRYPTO_FIPS_STRICT=1: EVP_aes_256_gcm seal failed")
    } else { None }
}

pub fn try_aes_256_gcm_open(key: &[u8], nonce: &[u8], cipher_tag: &[u8], aad: &[u8]) -> Option<Option<Vec<u8>>> {
    let lib = require_lib()?;
    if key.len() != 32 || nonce.len() != 12 || cipher_tag.len() < 16 || aad.len() > i32::MAX as usize {
        return None;
    }
    let ct_len = cipher_tag.len() - 16;
    if ct_len > i32::MAX as usize { return None; }
    let cipher = lib.call("EVP_aes_256_gcm", &[]).ok().filter(|&p| p != 0)?;
    let raw = lib.call("EVP_CIPHER_CTX_new", &[]).ok().filter(|&p| p != 0)?;
    let ctx = CipherCtx(lib, raw);
    let mut out = vec![0u8; ct_len];
    let mut tag_buf = [0u8; 16];
    tag_buf.copy_from_slice(&cipher_tag[ct_len..]);
    let (mut outl, mut finl, mut aadl) = (0i32, 0i32, 0i32);
    let dummy = [0u8; 1];
    let setup_ok = ok_int(lib.call("EVP_DecryptInit_ex", &[ctx.1, cipher, 0, key.as_ptr() as u64, nonce.as_ptr() as u64]))
        && (aad.is_empty() || ok_int(lib.call("EVP_DecryptUpdate", &[ctx.1, 0, from_mut(&mut aadl) as u64, aad.as_ptr() as u64, aad.len() as u32 as u64])))
        && (ct_len == 0 || ok_int(lib.call("EVP_DecryptUpdate", &[ctx.1, out.as_mut_ptr() as u64, from_mut(&mut outl) as u64, slice_ptr(&cipher_tag[..ct_len], &dummy), ct_len as u32 as u64])))
        && ok_int(lib.call("EVP_CIPHER_CTX_ctrl", &[ctx.1, EVP_CTRL_GCM_SET_TAG, 16, tag_buf.as_mut_ptr() as u64]));
    if !setup_ok {
        return if is_fips_strict() { panic!("HELO_CRYPTO_FIPS_STRICT=1: EVP_aes_256_gcm setup failed") } else { None };
    }
    if ok_int(lib.call("EVP_DecryptFinal_ex", &[ctx.1, out[outl as usize..].as_mut_ptr() as u64, from_mut(&mut finl) as u64])) && (outl + finl) as usize == ct_len {
        Some(Some(out))
    } else {
        Some(None)
    }
}
