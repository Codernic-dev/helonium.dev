// SPDX-License-Identifier: Apache-2.0

use std::fs;
use std::io;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::{SystemTime, UNIX_EPOCH};

use crate::blake3::Blake3Hasher;
use crate::codegen::Target;
use crate::jit_disk_cache_auth::{compute_frame_mac, hash_compiler_identity, load_or_create_hmac_key, verify_frame_mac};

const MAGIC: &[u8; 8] = b"HELOJIT2";
const FORMAT_VERSION: u32 = 2;
const HEADER_LEN: usize = 8 + 4 + 4 + 32;
pub const MAX_DISK_ENTRIES: usize = 512;
static TMP_SEQ: AtomicU64 = AtomicU64::new(0);

pub fn cache_dir() -> PathBuf {
    if let Ok(dir) = std::env::var("HELO_JIT_CACHE_DIR") {
        if !dir.is_empty() {
            return PathBuf::from(dir);
        }
    }
    if let Ok(home) = std::env::var("HOME").or_else(|_| std::env::var("USERPROFILE")) {
        if !home.is_empty() {
            return PathBuf::from(home).join(".helonium/cache/jit-plugins");
        }
    }
    std::env::temp_dir().join("helonium-jit-plugins")
}

pub fn cache_key(src_bytes: &[u8], max_caps: u32) -> [u8; 32] {
    let arch = Target::host().name().as_bytes();
    let mut h = Blake3Hasher::new();
    h.update(&FORMAT_VERSION.to_le_bytes());
    hash_compiler_identity(&mut h);
    h.update(&(arch.len() as u32).to_le_bytes());
    h.update(arch);
    h.update(&max_caps.to_le_bytes());
    h.update(&(src_bytes.len() as u64).to_le_bytes());
    h.update(src_bytes);
    h.finalize()
}

pub fn key_hex(key: &[u8; 32]) -> String {
    let mut s = String::with_capacity(64);
    for b in key {
        use std::fmt::Write;
        let _ = write!(s, "{b:02x}");
    }
    s
}

pub fn entry_path(dir: &Path, key: &[u8; 32]) -> PathBuf {
    dir.join(format!("{}.jit", key_hex(key)))
}

fn encode_entry(key: &[u8; 32], eff_caps: u32, payload: &[u8]) -> Option<Vec<u8>> {
    let len_u32 = u32::try_from(payload.len()).ok()?;
    let mut buf = Vec::with_capacity(HEADER_LEN + payload.len());
    buf.extend_from_slice(MAGIC);
    buf.extend_from_slice(&eff_caps.to_le_bytes());
    buf.extend_from_slice(&len_u32.to_le_bytes());
    let mac = compute_frame_mac(key, &buf[..16], payload);
    buf.extend_from_slice(&mac);
    buf.extend_from_slice(payload);
    Some(buf)
}

fn decode_entry(key: &[u8; 32], raw: &[u8]) -> Option<(u32, Vec<u8>)> {
    if raw.len() < HEADER_LEN || &raw[..8] != MAGIC { return None; }
    let eff_caps = u32::from_le_bytes([raw[8], raw[9], raw[10], raw[11]]);
    let payload_len = u32::from_le_bytes([raw[12], raw[13], raw[14], raw[15]]) as usize;
    if HEADER_LEN.checked_add(payload_len) != Some(raw.len()) { return None; }
    let payload = &raw[HEADER_LEN..];
    if !verify_frame_mac(key, &raw[..16], payload, &raw[16..48]) { return None; }
    Some((eff_caps, payload.to_vec()))
}

fn prune_if_needed(dir: &Path, incoming: &Path) {
    if incoming.exists() {
        return;
    }
    let Ok(rd) = fs::read_dir(dir) else { return };
    let mut entries: Vec<(SystemTime, PathBuf)> = Vec::new();
    for item in rd.flatten() {
        let p = item.path();
        if p.extension().and_then(|e| e.to_str()) != Some("jit") {
            continue;
        }
        let mtime = item.metadata().and_then(|m| m.modified()).unwrap_or(UNIX_EPOCH);
        entries.push((mtime, p));
    }
    if entries.len() < MAX_DISK_ENTRIES {
        return;
    }
    let remove_count = entries.len() + 1 - MAX_DISK_ENTRIES;
    entries.sort_by(|a, b| a.0.cmp(&b.0).then_with(|| a.1.cmp(&b.1)));
    for (_, p) in entries.into_iter().take(remove_count) {
        let _ = fs::remove_file(p);
    }
}

pub fn get_in_dir(dir: &Path, src_bytes: &[u8], max_caps: u32) -> Option<(u32, Vec<u8>)> {
    let key = load_or_create_hmac_key(dir).ok()?;
    let path = entry_path(dir, &cache_key(src_bytes, max_caps));
    let raw = fs::read(&path).ok()?;
    match decode_entry(&key, &raw) {
        Some(hit) => Some(hit),
        None => { let _ = fs::remove_file(&path); None }
    }
}

pub fn put_in_dir(dir: &Path, src_bytes: &[u8], max_caps: u32, eff_caps: u32, payload: &[u8]) -> io::Result<()> {
    fs::create_dir_all(dir)?;
    let hmac_key = load_or_create_hmac_key(dir).map_err(io::Error::other)?;
    let key = cache_key(src_bytes, max_caps);
    let final_path = entry_path(dir, &key);
    prune_if_needed(dir, &final_path);
    let encoded = encode_entry(&hmac_key, eff_caps, payload)
        .ok_or_else(|| io::Error::new(io::ErrorKind::InvalidInput, "plugin payload exceeds u32"))?;
    let seq = TMP_SEQ.fetch_add(1, Ordering::Relaxed);
    let tmp_path = dir.join(format!(".tmp.{}.{}.{}.part", key_hex(&key), std::process::id(), seq));
    if let Err(e) = fs::write(&tmp_path, &encoded) {
        let _ = fs::remove_file(&tmp_path);
        return Err(e);
    }
    if let Err(e) = fs::rename(&tmp_path, &final_path) {
        let _ = fs::remove_file(&tmp_path);
        return Err(e);
    }
    Ok(())
}

pub fn get(src_bytes: &[u8], max_caps: u32) -> Option<(u32, Vec<u8>)> {
    if crate::jit_disk_cache_auth::disk_cache_disabled() { return None; }
    get_in_dir(&cache_dir(), src_bytes, max_caps)
}

pub fn put(src_bytes: &[u8], max_caps: u32, eff_caps: u32, payload: &[u8]) -> io::Result<()> {
    if crate::jit_disk_cache_auth::disk_cache_disabled() { return Ok(()); }
    put_in_dir(&cache_dir(), src_bytes, max_caps, eff_caps, payload)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn temp_test_dir(tag: &str) -> PathBuf {
        let seq = TMP_SEQ.fetch_add(1, Ordering::Relaxed);
        let dir = std::env::temp_dir().join(format!("helo_jit_disk_unit_{tag}_{}_{seq}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(&dir).unwrap();
        dir
    }

    #[test]
    fn roundtrip_and_corruption_fail_closed() {
        let dir = temp_test_dir("corrupt");
        let src = b"fn main() -> i64 { 42 }";
        put_in_dir(&dir, src, 7, 3, b"blob-payload").unwrap();
        assert_eq!(get_in_dir(&dir, src, 7), Some((3, b"blob-payload".to_vec())));
        assert_eq!(get_in_dir(&dir, src, 9), None);
        let p = entry_path(&dir, &cache_key(src, 7));
        let mut raw = fs::read(&p).unwrap();
        let last = raw.len() - 1;
        raw[last] ^= 0xff;
        fs::write(&p, &raw).unwrap();
        assert_eq!(get_in_dir(&dir, src, 7), None);
        assert!(!p.exists(), "corrupted entry must be deleted");
        let digest = crate::blake3::hash_bytes(b"unauth");
        let unsigned = [MAGIC.as_slice(), &3u32.to_le_bytes(), &6u32.to_le_bytes(), &digest, b"unauth"].concat();
        fs::write(&p, &unsigned).unwrap();
        assert_eq!(get_in_dir(&dir, src, 7), None, "plain hash without HMAC must fail closed");
        assert!(!p.exists(), "forged entry must be deleted");
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn bounds_disk_entries_at_max() {
        let dir = temp_test_dir("bound");
        for i in 0..(MAX_DISK_ENTRIES + 12) {
            let src = format!("fn f_{i}() -> i64 {{ {i} }}");
            put_in_dir(&dir, src.as_bytes(), 1, 1, b"x").unwrap();
        }
        let count = fs::read_dir(&dir).unwrap().flatten()
            .filter(|e| e.path().extension().and_then(|s| s.to_str()) == Some("jit"))
            .count();
        assert!(count <= MAX_DISK_ENTRIES, "count={count} > {MAX_DISK_ENTRIES}");
        let _ = fs::remove_dir_all(&dir);
    }
}
