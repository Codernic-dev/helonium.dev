// SPDX-License-Identifier: Apache-2.0

use std::fs;
use std::path::Path;
use std::sync::atomic::{AtomicU64, Ordering};

use crate::blake3::{self, Blake3Hasher};
use crate::rt::crypto::{constant_time_eq, hmac_sha256};

static KEY_TMP_SEQ: AtomicU64 = AtomicU64::new(0);

#[cfg(any(target_arch = "x86", target_arch = "x86_64"))]
pub(crate) fn host_isa_fingerprint() -> u64 {
    let mut bits = 0u64;
    if std::arch::is_x86_feature_detected!("avx2") { bits |= 1 << 0; }
    if std::arch::is_x86_feature_detected!("fma") { bits |= 1 << 1; }
    if std::arch::is_x86_feature_detected!("sse4.2") { bits |= 1 << 2; }
    if std::arch::is_x86_feature_detected!("avx") { bits |= 1 << 3; }
    bits
}

#[cfg(target_arch = "aarch64")]
pub(crate) fn host_isa_fingerprint() -> u64 {
    let mut bits = 0u64;
    if std::arch::is_aarch64_feature_detected!("neon") { bits |= 1 << 0; }
    if std::arch::is_aarch64_feature_detected!("fp16") { bits |= 1 << 1; }
    if std::arch::is_aarch64_feature_detected!("dotprod") { bits |= 1 << 2; }
    bits
}

#[cfg(not(any(target_arch = "x86", target_arch = "x86_64", target_arch = "aarch64")))]
pub(crate) fn host_isa_fingerprint() -> u64 { 0 }

pub(crate) fn hash_compiler_identity(h: &mut Blake3Hasher) {
    for tag in [env!("CARGO_PKG_VERSION"), env!("HELO_GIT_SHA"), env!("HELO_GIT_REV")] {
        h.update(&(tag.len() as u32).to_le_bytes());
        h.update(tag.as_bytes());
    }
    h.update(&host_isa_fingerprint().to_le_bytes());
}

fn write_restricted_key_file(path: &Path, key: &[u8; 32]) -> std::io::Result<()> {
    #[cfg(unix)]
    {
        use std::io::Write;
        use std::os::unix::fs::OpenOptionsExt;
        let mut f = fs::OpenOptions::new().write(true).create_new(true).mode(0o600).open(path)?;
        f.write_all(key)
    }
    #[cfg(not(unix))]
    fs::write(path, key)
}

pub(crate) fn load_or_create_hmac_key(dir: &Path) -> Result<[u8; 32], String> {
    if let Ok(env_key) = std::env::var("HELO_CACHE_KEY") {
        if !env_key.is_empty() {
            return Ok(blake3::hash_bytes(env_key.as_bytes()));
        }
    }
    let key_path = dir.join(".cache_hmac.key");
    if let Ok(existing) = fs::read(&key_path) {
        if let Ok(arr) = <[u8; 32]>::try_from(existing.as_slice()) { return Ok(arr); }
    }
    fs::create_dir_all(dir).map_err(|e| format!("cache key dir error: {e}"))?;
    let key = crate::rt::plugin_os_ipc::generate_prov_key()?;
    let seq = KEY_TMP_SEQ.fetch_add(1, Ordering::Relaxed);
    let tmp = dir.join(format!(".cache_hmac.{}.{seq}.tmp", std::process::id()));
    let _ = fs::remove_file(&tmp);
    write_restricted_key_file(&tmp, &key).map_err(|e| format!("cache key tmp error: {e}"))?;
    let linked = fs::hard_link(&tmp, &key_path);
    let _ = fs::remove_file(&tmp);
    if linked.is_ok() { return Ok(key); }
    if let Ok(existing) = fs::read(&key_path) {
        if let Ok(arr) = <[u8; 32]>::try_from(existing.as_slice()) { return Ok(arr); }
    }
    fs::write(&key_path, key).map_err(|e| format!("cache key persist error: {e}"))?;
    Ok(key)
}

pub(crate) fn compute_frame_mac(key: &[u8; 32], header_prefix: &[u8], payload: &[u8]) -> [u8; 32] {
    let mut msg = Vec::with_capacity(header_prefix.len() + payload.len());
    msg.extend_from_slice(header_prefix);
    msg.extend_from_slice(payload);
    hmac_sha256(key, &msg)
}

pub(crate) fn verify_frame_mac(key: &[u8; 32], header_prefix: &[u8], payload: &[u8], tag: &[u8]) -> bool {
    let expected = compute_frame_mac(key, header_prefix, payload);
    constant_time_eq(&expected, tag)
}
