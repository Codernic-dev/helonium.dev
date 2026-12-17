// SPDX-License-Identifier: Apache-2.0

use std::fs;
use std::path::{Path, PathBuf};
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

pub(crate) fn disk_cache_disabled_val(val: Option<&std::ffi::OsStr>) -> bool {
    val == Some(std::ffi::OsStr::new("1"))
}

pub(crate) fn disk_cache_disabled() -> bool {
    disk_cache_disabled_val(std::env::var_os("HELO_JIT_CACHE_DISABLE").as_deref())
}

fn resolve_hmac_key_path_for(dir: &Path, key_file: Option<&str>, home: Option<&str>) -> PathBuf {
    if let Some(p) = key_file.filter(|s| !s.is_empty()) {
        return PathBuf::from(p);
    }
    if let Some(h) = home.filter(|s| !s.is_empty()) {
        let def_cache = PathBuf::from(h).join(".helonium").join("cache");
        if dir.starts_with(&def_cache) {
            return PathBuf::from(h).join(".helonium").join("keys").join("cache_hmac.key");
        }
    }
    dir.join(".cache_hmac.key")
}

fn resolve_hmac_key_path(dir: &Path) -> PathBuf {
    let kf = std::env::var("HELO_CACHE_KEY_FILE").ok();
    let home = std::env::var("HOME").or_else(|_| std::env::var("USERPROFILE")).ok();
    resolve_hmac_key_path_for(dir, kf.as_deref(), home.as_deref())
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

fn ensure_key_parent(parent: &Path) -> Result<(), String> {
    fs::create_dir_all(parent).map_err(|e| format!("cache key dir error: {e}"))?;
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        let _ = fs::set_permissions(parent, fs::Permissions::from_mode(0o700));
    }
    Ok(())
}

pub(crate) fn load_or_create_hmac_key(dir: &Path) -> Result<[u8; 32], String> {
    if let Ok(env_key) = std::env::var("HELO_CACHE_KEY") {
        if !env_key.is_empty() { return Ok(blake3::hash_bytes(env_key.as_bytes())); }
    }
    let key_path = resolve_hmac_key_path(dir);
    if let Ok(existing) = fs::read(&key_path) {
        if let Ok(arr) = <[u8; 32]>::try_from(existing.as_slice()) { return Ok(arr); }
    }
    let parent = key_path.parent().unwrap_or(dir);
    ensure_key_parent(parent)?;
    let key = crate::rt::plugin_os_ipc::generate_prov_key()?;
    let seq = KEY_TMP_SEQ.fetch_add(1, Ordering::Relaxed);
    let tmp = parent.join(format!(".cache_hmac.{}.{seq}.tmp", std::process::id()));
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

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn key_path_separates_default_and_override_from_cache_dir() {
        let def_cache = Path::new("/tmp/h/.helonium/cache/jit");
        assert_eq!(
            resolve_hmac_key_path_for(def_cache, None, Some("/tmp/h")),
            PathBuf::from("/tmp/h/.helonium/keys/cache_hmac.key")
        );
        assert_eq!(
            resolve_hmac_key_path_for(def_cache, Some("/etc/helo/k"), Some("/tmp/h")),
            PathBuf::from("/etc/helo/k")
        );
        let custom = Path::new("/tmp/custom_cache");
        assert_eq!(resolve_hmac_key_path_for(custom, None, Some("/tmp/h")), custom.join(".cache_hmac.key"));
        assert!(disk_cache_disabled_val(Some(std::ffi::OsStr::new("1"))));
        assert!(!disk_cache_disabled_val(Some(std::ffi::OsStr::new("0"))));
        assert!(!disk_cache_disabled_val(None));
    }

    #[cfg(unix)]
    #[test]
    fn restricted_key_dir_and_file_permissions() {
        use std::os::unix::fs::PermissionsExt;
        let seq = KEY_TMP_SEQ.fetch_add(1, Ordering::Relaxed);
        let base = std::env::temp_dir().join(format!("helo_key_perm_{}_{seq}", std::process::id()));
        let key_dir = base.join("keys");
        let key_file = key_dir.join("cache_hmac.key");
        ensure_key_parent(&key_dir).unwrap();
        write_restricted_key_file(&key_file, &[0x5au8; 32]).unwrap();
        assert_eq!(fs::metadata(&key_dir).unwrap().permissions().mode() & 0o777, 0o700);
        assert_eq!(fs::metadata(&key_file).unwrap().permissions().mode() & 0o777, 0o600);
        let _ = fs::remove_dir_all(&base);
    }
}
