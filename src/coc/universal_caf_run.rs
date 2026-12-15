// SPDX-License-Identifier: Apache-2.0

use std::fs::{self, OpenOptions};
use std::io::{ErrorKind, Write};
use std::path::{Path, PathBuf};
use std::process::{Command, ExitStatus};
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::Duration;

use crate::blake3::{hash_bytes, hash_hex};
use crate::codegen::Target;
use super::universal_caf::{
    build_caf_signing_msg, CafEntry, CAF_KIND_NATIVE, CAF_KIND_WASM, HCAF_V2_HEADER_LEN,
    MAGIC_HCAF_V2,
};

const MAX_CAF_ENTRIES: usize = 1024;
static CAF_TMP_SEQ: AtomicU64 = AtomicU64::new(0);

#[derive(Clone, Debug)]
pub struct UniversalCafIndex {
    pub signed: bool,
    pub signer_hex: Option<String>,
    pub bundle_blake3: String,
    pub entries: Vec<CafEntry>,
}

struct TempExecGuard(PathBuf);
impl Drop for TempExecGuard {
    fn drop(&mut self) { let _ = fs::remove_file(&self.0); }
}

fn read_slice<'a>(b: &'a [u8], off: usize, len: usize, label: &str) -> Result<&'a [u8], String> {
    let end = off.checked_add(len).ok_or_else(|| format!("{label} offset overflow in .caf v2"))?;
    b.get(off..end).ok_or_else(|| format!("truncated {label} in .caf v2"))
}

fn read_u16(b: &[u8], off: usize) -> Result<usize, String> {
    let s = read_slice(b, off, 2, "u16")?;
    Ok(u16::from_le_bytes([s[0], s[1]]) as usize)
}

fn read_u32(b: &[u8], off: usize) -> Result<u32, String> {
    let s = read_slice(b, off, 4, "u32")?;
    Ok(u32::from_le_bytes([s[0], s[1], s[2], s[3]]))
}

fn read_u64(b: &[u8], off: usize) -> Result<usize, String> {
    let arr: [u8; 8] = read_slice(b, off, 8, "u64")?.try_into().map_err(|_| "invalid u64 slice")?;
    usize::try_from(u64::from_le_bytes(arr)).map_err(|_| "entry size overflow in .caf v2".to_string())
}

fn read_arr32(b: &[u8], off: usize) -> Result<[u8; 32], String> {
    read_slice(b, off, 32, "digest")?.try_into().map_err(|_| "invalid 32-byte slice".to_string())
}

fn read_len_str(bytes: &[u8], off: usize, label: &str) -> Result<(String, usize), String> {
    let len = read_u16(bytes, off)?;
    let start = off.checked_add(2).ok_or("offset overflow")?;
    let end = start.checked_add(len).ok_or("length overflow")?;
    let s = std::str::from_utf8(bytes.get(start..end).ok_or_else(|| format!("bad {label}"))?)
        .map_err(|_| format!("non-utf8 {label}"))?.to_string();
    Ok((s, end))
}

fn parse_one_entry(bytes: &[u8], cur: &mut usize) -> Result<CafEntry, String> {
    let (path, p_end) = read_len_str(bytes, *cur, "path")?;
    let (target_tag, t_end) = read_len_str(bytes, p_end, "tag")?;
    let kind = *bytes.get(t_end).ok_or("missing kind")?;
    let d_off = t_end.checked_add(1).ok_or("entry header overflow")?;
    let dlen = read_u64(bytes, d_off)?;
    let b3_off = d_off.checked_add(8).ok_or("entry digest overflow")?;
    let blake3 = read_arr32(bytes, b3_off)?;
    let data_start = b3_off.checked_add(32).ok_or("entry payload overflow")?;
    let data_end = data_start.checked_add(dlen).ok_or("entry payload length overflow")?;
    let data = bytes.get(data_start..data_end).ok_or("truncated entry payload")?.to_vec();
    if hash_bytes(&data) != blake3 { return Err(format!("entry `{path}` BLAKE3 integrity mismatch")); }
    *cur = data_end;
    Ok(CafEntry { path, target_tag, kind, blake3, bytes: data })
}

fn parse_entries(bytes: &[u8], count: usize) -> Result<Vec<CafEntry>, String> {
    let mut cur = HCAF_V2_HEADER_LEN;
    let mut entries = Vec::with_capacity(count);
    for _ in 0..count {
        entries.push(parse_one_entry(bytes, &mut cur)?);
    }
    if cur != bytes.len() {
        return Err("trailing bytes in .caf v2 bundle".to_string());
    }
    Ok(entries)
}

pub fn inspect_universal_caf(bytes: &[u8], expected_pk: Option<&[u8; 32]>) -> Result<UniversalCafIndex, String> {
    if bytes.len() < HCAF_V2_HEADER_LEN || bytes.get(0..6) != Some(MAGIC_HCAF_V2.as_slice()) {
        return Err("invalid HCAF v2 bundle header".to_string());
    }
    if bytes[6..8] != [0, 0] || bytes[40] > 1 || bytes[41..44] != [0, 0, 0] {
        return Err("invalid HCAF v2 header flags or reserved bytes".to_string());
    }
    let (manifest_b3, signed_flag, pubkey) = (read_arr32(bytes, 8)?, bytes[40], read_arr32(bytes, 44)?);
    let sig_s = bytes.get(76..140).ok_or("truncated signature")?;
    let sig: [u8; 64] = sig_s.try_into().map_err(|_| "bad signature length")?;
    if expected_pk.is_some_and(|exp| signed_flag == 0 || exp != &pubkey) {
        return Err("bundle signer public key is not trusted".to_string());
    }
    let count = read_u32(bytes, 140)? as usize;
    if count == 0 || count > MAX_CAF_ENTRIES {
        return Err("invalid HCAF v2 entry count".to_string());
    }
    let entries = parse_entries(bytes, count)?;
    let msg = build_caf_signing_msg(&manifest_b3, &entries);
    if signed_flag != 0 {
        if !crate::rt::crypto::ed25519::verify(&pubkey, &msg, &sig) {
            return Err("bundle Ed25519 signature verification failed".to_string());
        }
    } else if pubkey != [0u8; 32] || sig[32..64] != [0u8; 32] || hash_bytes(&msg) != sig[0..32] {
        return Err("bundle BLAKE3 integrity or padding verification failed".to_string());
    }
    Ok(UniversalCafIndex {
        signed: signed_flag != 0,
        signer_hex: (signed_flag != 0).then(|| crate::sdk::hex_encode(&pubkey)),
        bundle_blake3: hash_hex(bytes),
        entries,
    })
}

pub fn inspect_universal_caf_with_env_trust(bytes: &[u8]) -> Result<UniversalCafIndex, String> {
    let pk = crate::rt::plugin_capsule::resolve_env_trusted_pubkey()?;
    inspect_universal_caf(bytes, pk.as_ref())
}

fn find_native_match(entries: &[CafEntry], host: Target) -> Option<&CafEntry> {
    let exact = entries.iter().find(|e| e.kind == CAF_KIND_NATIVE && e.target_tag == host.name());
    if exact.is_some() { return exact; }
    if matches!(host, Target::MacosArm64 | Target::MacosX64) {
        return entries.iter().find(|e| e.kind == CAF_KIND_NATIVE && e.target_tag == Target::MacosUniversal.name());
    }
    None
}

fn write_unique_temp_exec(bytes: &[u8], ext: &str) -> Result<TempExecGuard, String> {
    let dir = std::env::temp_dir();
    for _ in 0..8 {
        let seq = CAF_TMP_SEQ.fetch_add(1, Ordering::Relaxed);
        let path = dir.join(format!("helo_caf_run_{}_{}{}", std::process::id(), seq, ext));
        let mut opts = OpenOptions::new();
        opts.write(true).create_new(true);
        #[cfg(unix)]
        { use std::os::unix::fs::OpenOptionsExt; opts.mode(0o700); }
        match opts.open(&path) {
            Ok(mut f) => {
                let guard = TempExecGuard(path);
                f.write_all(bytes).and_then(|()| f.flush()).map_err(|e| e.to_string())?;
                return Ok(guard);
            }
            Err(e) if e.kind() == ErrorKind::AlreadyExists => continue,
            Err(e) => return Err(e.to_string()),
        }
    }
    Err("failed to allocate unique temporary CAF executable".to_string())
}

fn exec_status_retry(path: &Path, program_args: &[String]) -> Result<ExitStatus, String> {
    for attempt in 0..9u64 {
        match Command::new(path).args(program_args).status() {
            Ok(st) => return Ok(st),
            Err(e) if e.kind() == ErrorKind::ExecutableFileBusy || e.raw_os_error() == Some(26) => {
                std::thread::sleep(Duration::from_millis(5 * (attempt + 1).min(4)));
            }
            Err(e) => return Err(e.to_string()),
        }
    }
    Command::new(path).args(program_args).status().map_err(|e| e.to_string())
}

pub fn run_universal_caf(
    path: &Path, program_args: &[String], expected_pk: Option<&[u8; 32]>,
) -> Result<(i32, String), String> {
    let bytes = fs::read(path).map_err(|e| format!("cannot read {}: {e}", path.display()))?;
    let index = inspect_universal_caf(&bytes, expected_pk)?;
    let host = Target::host();
    if let Some(nat) = find_native_match(&index.entries, host) {
        let tmp = write_unique_temp_exec(&nat.bytes, host.default_extension())?;
        let status = exec_status_retry(&tmp.0, program_args)?;
        return Ok((status.code().unwrap_or(1), host.name().to_string()));
    }
    if let Some(wasm) = index.entries.iter().find(|e| e.kind == CAF_KIND_WASM) {
        let out = crate::codegen::wasm32::validate_and_run_wasm(&wasm.bytes, "_start", &[])?;
        if !out.stdout.is_empty() { print!("{}", out.stdout); }
        return Ok((out.exit_code, "wasm32-vm-fallback".to_string()));
    }
    Err(format!("no compatible native (`{}`) or wasm32 fallback slice in {}", host.name(), path.display()))
}

pub fn run_universal_caf_with_env_trust(path: &Path, program_args: &[String]) -> Result<(i32, String), String> {
    let pk = crate::rt::plugin_capsule::resolve_env_trusted_pubkey()?;
    run_universal_caf(path, program_args, pk.as_ref())
}
