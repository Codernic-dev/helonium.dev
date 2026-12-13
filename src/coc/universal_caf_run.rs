// SPDX-License-Identifier: Apache-2.0

use std::fs;
use std::path::Path;
use std::process::Command;

use crate::blake3::{hash_bytes, hash_hex};
use crate::codegen::Target;
use super::universal_caf::{
    build_caf_signing_msg, CafEntry, CAF_KIND_NATIVE, CAF_KIND_WASM, HCAF_V2_HEADER_LEN,
    MAGIC_HCAF_V2,
};

#[derive(Clone, Debug)]
pub struct UniversalCafIndex {
    pub signed: bool,
    pub signer_hex: Option<String>,
    pub bundle_blake3: String,
    pub entries: Vec<CafEntry>,
}

fn read_u16(b: &[u8], off: usize) -> Result<usize, String> {
    let s = b.get(off..off + 2).ok_or("truncated u16 in .caf v2")?;
    Ok(u16::from_le_bytes([s[0], s[1]]) as usize)
}

fn read_u32(b: &[u8], off: usize) -> Result<u32, String> {
    let s = b.get(off..off + 4).ok_or("truncated u32 in .caf v2")?;
    Ok(u32::from_le_bytes([s[0], s[1], s[2], s[3]]))
}

fn read_u64(b: &[u8], off: usize) -> Result<usize, String> {
    let s = b.get(off..off + 8).ok_or("truncated u64 in .caf v2")?;
    let arr: [u8; 8] = s.try_into().map_err(|_| "invalid u64 slice")?;
    Ok(u64::from_le_bytes(arr) as usize)
}

fn read_arr32(b: &[u8], off: usize) -> Result<[u8; 32], String> {
    let s = b.get(off..off + 32).ok_or("truncated 32-byte digest in .caf v2")?;
    let arr: [u8; 32] = s.try_into().map_err(|_| "invalid 32-byte slice")?;
    Ok(arr)
}

fn parse_entries(bytes: &[u8], count: usize) -> Result<Vec<CafEntry>, String> {
    let mut cur = HCAF_V2_HEADER_LEN;
    let mut entries = Vec::with_capacity(count);
    for _ in 0..count {
        let plen = read_u16(bytes, cur)?;
        cur += 2;
        let path = std::str::from_utf8(bytes.get(cur..cur + plen).ok_or("bad path")?)
            .map_err(|_| "non-utf8 path")?.to_string();
        cur += plen;
        let tlen = read_u16(bytes, cur)?;
        cur += 2;
        let target_tag = std::str::from_utf8(bytes.get(cur..cur + tlen).ok_or("bad tag")?)
            .map_err(|_| "non-utf8 tag")?.to_string();
        cur += tlen;
        let kind = *bytes.get(cur).ok_or("missing kind")?;
        cur += 1;
        let dlen = read_u64(bytes, cur)?;
        cur += 8;
        let blake3 = read_arr32(bytes, cur)?;
        cur += 32;
        let data = bytes.get(cur..cur + dlen).ok_or("truncated entry payload")?.to_vec();
        if hash_bytes(&data) != blake3 {
            return Err(format!("entry `{path}` BLAKE3 integrity mismatch"));
        }
        cur += dlen;
        entries.push(CafEntry { path, target_tag, kind, blake3, bytes: data });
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
    let manifest_b3 = read_arr32(bytes, 8)?;
    let signed_flag = bytes[40];
    let pubkey = read_arr32(bytes, 44)?;
    let sig_s = bytes.get(76..140).ok_or("truncated signature")?;
    let sig: [u8; 64] = sig_s.try_into().map_err(|_| "bad signature length")?;
    let count = read_u32(bytes, 140)? as usize;
    if expected_pk.is_some_and(|exp| signed_flag == 0 || exp != &pubkey) {
        return Err("bundle signer public key is not trusted".to_string());
    }
    let entries = parse_entries(bytes, count)?;
    let msg = build_caf_signing_msg(&manifest_b3, &entries);
    if signed_flag != 0 {
        if !crate::rt::crypto::ed25519::verify(&pubkey, &msg, &sig) {
            return Err("bundle Ed25519 signature verification failed".to_string());
        }
    } else if hash_bytes(&msg) != sig[0..32] {
        return Err("bundle BLAKE3 integrity verification failed".to_string());
    }
    Ok(UniversalCafIndex {
        signed: signed_flag != 0,
        signer_hex: (signed_flag != 0).then(|| crate::sdk::hex_encode(&pubkey)),
        bundle_blake3: hash_hex(bytes),
        entries,
    })
}

fn find_native_match(entries: &[CafEntry], host: Target) -> Option<&CafEntry> {
    let exact = entries.iter().find(|e| e.kind == CAF_KIND_NATIVE && e.target_tag == host.name());
    if exact.is_some() {
        return exact;
    }
    if matches!(host, Target::MacosArm64 | Target::MacosX64) {
        return entries.iter().find(|e| e.kind == CAF_KIND_NATIVE && e.target_tag == Target::MacosUniversal.name());
    }
    None
}

pub fn run_universal_caf(
    path: &Path,
    program_args: &[String],
    expected_pk: Option<&[u8; 32]>,
) -> Result<(i32, String), String> {
    let bytes = fs::read(path).map_err(|e| format!("cannot read {}: {e}", path.display()))?;
    let index = inspect_universal_caf(&bytes, expected_pk)?;
    let host = Target::host();
    if let Some(nat) = find_native_match(&index.entries, host) {
        let tmp = std::env::temp_dir().join(format!("helo_caf_run_{}{}", std::process::id(), host.default_extension()));
        fs::write(&tmp, &nat.bytes).map_err(|e| e.to_string())?;
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            let _ = fs::set_permissions(&tmp, fs::Permissions::from_mode(0o700));
        }
        let status = Command::new(&tmp).args(program_args).status().map_err(|e| e.to_string())?;
        let _ = fs::remove_file(&tmp);
        return Ok((status.code().unwrap_or(1), host.name().to_string()));
    }
    if let Some(wasm) = index.entries.iter().find(|e| e.kind == CAF_KIND_WASM) {
        let out = crate::codegen::wasm32::validate_and_run_wasm(&wasm.bytes, "_start", &[])?;
        if !out.stdout.is_empty() {
            print!("{}", out.stdout);
        }
        return Ok((out.exit_code, "wasm32-vm-fallback".to_string()));
    }
    Err(format!("no compatible native (`{}`) or wasm32 fallback slice in {}", host.name(), path.display()))
}
