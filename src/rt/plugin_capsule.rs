// SPDX-License-Identifier: Apache-2.0

pub const HPLUG_MAGIC: &[u8; 8] = b"HPLG\x01\x00\x00\x00";
pub const HPLUG_MAGIC_V2: &[u8; 8] = b"HPLG\x02\x00\x00\x00";
pub const HEADER_LEN: usize = 88;
pub const HEADER_LEN_V2: usize = 152;

pub const ARCH_X86_64: u8 = 1;
pub const ARCH_AARCH64: u8 = 2;
pub const ARCH_RISCV64: u8 = 3;

pub fn host_arch_id() -> u8 {
    #[cfg(target_arch = "x86_64")]
    { ARCH_X86_64 }
    #[cfg(target_arch = "aarch64")]
    { ARCH_AARCH64 }
    #[cfg(not(any(target_arch = "x86_64", target_arch = "aarch64")))]
    { 0 }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PluginCapsule {
    pub arch_id: u8,
    pub cap_mask: u32,
    pub abi_hash: [u8; 32],
    pub blob: Vec<u8>,
}

fn build_header_prefix(magic: &[u8; 8], arch_id: u8, cap_mask: u32, abi_hash: &[u8; 32]) -> Vec<u8> {
    let mut out = Vec::with_capacity(48);
    out.extend_from_slice(magic);
    out.push(arch_id);
    out.extend_from_slice(&[0u8; 3]);
    out.extend_from_slice(&cap_mask.to_le_bytes());
    out.extend_from_slice(abi_hash);
    out
}

fn v2_signing_msg(arch_id: u8, cap_mask: u32, abi_hash: &[u8; 32], blob: &[u8]) -> Vec<u8> {
    let mut m = build_header_prefix(HPLUG_MAGIC_V2, arch_id, cap_mask, abi_hash);
    m.extend_from_slice(&(blob.len() as u64).to_le_bytes());
    m.extend_from_slice(blob);
    m
}

fn compute_capsule_digest(arch_id: u8, cap_mask: u32, abi_hash: &[u8; 32], blob: &[u8]) -> [u8; 32] {
    let mut auth = build_header_prefix(HPLUG_MAGIC, arch_id, cap_mask, abi_hash);
    auth.extend_from_slice(&(blob.len() as u64).to_le_bytes());
    auth.extend_from_slice(blob);
    crate::blake3::hash_bytes(&auth)
}

pub fn encode_hplug(cap: &PluginCapsule) -> Vec<u8> {
    let sig = compute_capsule_digest(cap.arch_id, cap.cap_mask, &cap.abi_hash, &cap.blob);
    let mut out = build_header_prefix(HPLUG_MAGIC, cap.arch_id, cap.cap_mask, &cap.abi_hash);
    out.extend_from_slice(&sig);
    out.extend_from_slice(&(cap.blob.len() as u64).to_le_bytes());
    out.extend_from_slice(&cap.blob);
    out
}

pub fn encode_hplug_signed(cap: &PluginCapsule, seed: &[u8; 32]) -> Vec<u8> {
    let (pubkey, _) = super::crypto::ed25519::keypair_from_seed(seed);
    let msg = v2_signing_msg(cap.arch_id, cap.cap_mask, &cap.abi_hash, &cap.blob);
    let sig = super::crypto::ed25519::sign(seed, &msg);
    let mut out = build_header_prefix(HPLUG_MAGIC_V2, cap.arch_id, cap.cap_mask, &cap.abi_hash);
    out.extend_from_slice(&(cap.blob.len() as u64).to_le_bytes());
    out.extend_from_slice(&pubkey);
    out.extend_from_slice(&sig);
    out.extend_from_slice(&cap.blob);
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

fn copy_arr<const N: usize>(b: &[u8]) -> [u8; N] {
    let mut out = [0u8; N];
    out.copy_from_slice(b);
    out
}

fn verify_v1(bytes: &[u8], expected_abi: Option<&[u8; 32]>) -> Result<PluginCapsule, String> {
    if bytes.len() < HEADER_LEN { return Err("capsule data too short for header".into()); }
    if bytes[9..12] != [0, 0, 0] { return Err("capsule non-zero reserved header bytes".into()); }
    let arch_id = bytes[8];
    if arch_id == 0 || arch_id != host_arch_id() {
        return Err(format!("capsule arch mismatch: got {}, host {}", arch_id, host_arch_id()));
    }
    let cap_mask = read_u32_le(bytes, 12);
    let abi_hash: [u8; 32] = copy_arr(&bytes[16..48]);
    let sig: [u8; 32] = copy_arr(&bytes[48..80]);
    let blob_len = usize::try_from(read_u64_le(bytes, 80)).map_err(|_| "capsule length overflow")?;
    let total = HEADER_LEN.checked_add(blob_len).ok_or_else(|| "capsule length overflow".to_string())?;
    if bytes.len() != total { return Err("capsule length mismatch".into()); }
    let blob = bytes[HEADER_LEN..total].to_vec();
    if !super::crypto::constant_time_eq(&compute_capsule_digest(arch_id, cap_mask, &abi_hash, &blob), &sig) {
        return Err("capsule signature verification failed".into());
    }
    if expected_abi.is_some_and(|exp| exp != &abi_hash) { return Err("capsule ABI hash mismatch".into()); }
    Ok(PluginCapsule { arch_id, cap_mask, abi_hash, blob })
}

fn verify_v2(
    bytes: &[u8], expected_abi: Option<&[u8; 32]>, expected_pk: Option<&[u8; 32]>,
) -> Result<PluginCapsule, String> {
    if bytes.len() < HEADER_LEN_V2 { return Err("v2 capsule data too short".into()); }
    if bytes[9..12] != [0, 0, 0] { return Err("capsule non-zero reserved header bytes".into()); }
    let arch_id = bytes[8];
    if arch_id == 0 || arch_id != host_arch_id() {
        return Err(format!("capsule arch mismatch: got {}, host {}", arch_id, host_arch_id()));
    }
    let cap_mask = read_u32_le(bytes, 12);
    let abi_hash: [u8; 32] = copy_arr(&bytes[16..48]);
    let blob_len = usize::try_from(read_u64_le(bytes, 48)).map_err(|_| "capsule length overflow")?;
    let pubkey: [u8; 32] = copy_arr(&bytes[56..88]);
    let sig: [u8; 64] = copy_arr(&bytes[88..152]);
    if expected_pk.is_some_and(|exp| exp != &pubkey) {
        return Err("capsule signer pubkey is not trusted".into());
    }
    let total = HEADER_LEN_V2.checked_add(blob_len).ok_or_else(|| "capsule length overflow".to_string())?;
    if bytes.len() != total { return Err("capsule length mismatch".into()); }
    let blob = bytes[HEADER_LEN_V2..total].to_vec();
    let msg = v2_signing_msg(arch_id, cap_mask, &abi_hash, &blob);
    if !super::crypto::ed25519::verify(&pubkey, &msg, &sig) {
        return Err("capsule Ed25519 signature verification failed".into());
    }
    if expected_abi.is_some_and(|exp| exp != &abi_hash) { return Err("capsule ABI hash mismatch".into()); }
    Ok(PluginCapsule { arch_id, cap_mask, abi_hash, blob })
}

pub fn parse_trusted_pubkey_str(raw: &str) -> Result<Option<[u8; 32]>, String> {
    if raw.trim().is_empty() {
        return Ok(None);
    }
    let bytes = crate::rt::bytes_rt::parse_hex_bytes(raw);
    let pk = <[u8; 32]>::try_from(bytes.as_slice())
        .map_err(|_| "invalid HELO_PLUGIN_TRUSTED_PUBKEY: expected 32-byte hex Ed25519 pubkey".to_string())?;
    Ok(Some(pk))
}

pub(crate) fn resolve_env_trusted_pubkey() -> Result<Option<[u8; 32]>, String> {
    match std::env::var("HELO_PLUGIN_TRUSTED_PUBKEY") {
        Ok(raw) => parse_trusted_pubkey_str(&raw),
        Err(std::env::VarError::NotPresent) => Ok(None),
        Err(std::env::VarError::NotUnicode(_)) => {
            Err("invalid HELO_PLUGIN_TRUSTED_PUBKEY: non-UTF-8 value".to_string())
        }
    }
}

pub fn env_trusted_pubkey() -> Option<[u8; 32]> {
    resolve_env_trusted_pubkey().ok().flatten()
}

pub fn decode_and_verify_hplug_trusted(
    bytes: &[u8], expected_abi: Option<&[u8; 32]>, expected_pk: Option<&[u8; 32]>,
) -> Result<PluginCapsule, String> {
    if bytes.len() < 8 { return Err("capsule data too short for header".into()); }
    if &bytes[0..8] == HPLUG_MAGIC_V2 {
        return verify_v2(bytes, expected_abi, expected_pk);
    }
    if &bytes[0..8] == HPLUG_MAGIC {
        if expected_pk.is_some() { return Err("unsigned v1 capsule rejected".into()); }
        return verify_v1(bytes, expected_abi);
    }
    Err("invalid capsule magic".into())
}

pub fn decode_and_verify_hplug(bytes: &[u8], expected_abi: Option<&[u8; 32]>) -> Result<PluginCapsule, String> {
    let pk = resolve_env_trusted_pubkey()?;
    decode_and_verify_hplug_trusted(bytes, expected_abi, pk.as_ref())
}

pub fn call_extern_c_i64(sym_name: &str, args: &[u64]) -> Result<u64, String> {
    crate::rt::ffi::call_extern_c_i64(sym_name, args)
}
