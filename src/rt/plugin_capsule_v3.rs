// SPDX-License-Identifier: Apache-2.0

use super::plugin_capsule::{host_arch_id, resolve_env_trusted_pubkey};

pub const HPLUG_MAGIC_V3: &[u8; 8] = b"HPLG\x03\x00\x00\x00";
pub const HEADER_LEN_V3: usize = 148;
pub const DIR_ENTRY_LEN_V3: usize = 44;

pub const ARCH_WASM32: u8 = 4;
pub const OS_ANY: u8 = 0;
pub const OS_LINUX: u8 = 1;
pub const OS_MACOS: u8 = 2;
pub const OS_WINDOWS: u8 = 4;

pub const PAYLOAD_GPU_PTX: u8 = 16;
pub const PAYLOAD_GPU_SPIRV: u8 = 17;
pub const PAYLOAD_GPU_METAL: u8 = 18;
pub const PAYLOAD_GPU_WGSL: u8 = 19;

pub fn host_os_mask() -> u8 {
    #[cfg(target_os = "linux")]
    { OS_LINUX }
    #[cfg(target_os = "macos")]
    { OS_MACOS }
    #[cfg(target_os = "windows")]
    { OS_WINDOWS }
    #[cfg(not(any(target_os = "linux", target_os = "macos", target_os = "windows")))]
    { OS_ANY }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct CapsuleSlice {
    pub kind: u8,
    pub os_mask: u8,
    pub blake3: [u8; 32],
    pub bytes: Vec<u8>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct UniversalCapsule {
    pub cap_mask: u32,
    pub abi_hash: [u8; 32],
    pub slices: Vec<CapsuleSlice>,
    pub pubkey: Option<[u8; 32]>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SelectedSlice {
    pub kind: u8,
    pub bytes: Vec<u8>,
}

fn build_v3_signing_msg(cap: &UniversalCapsule) -> Vec<u8> {
    let mut m = Vec::with_capacity(64 + cap.slices.len() * 64);
    m.extend_from_slice(HPLUG_MAGIC_V3);
    m.extend_from_slice(&cap.cap_mask.to_le_bytes());
    m.extend_from_slice(&cap.abi_hash);
    m.extend_from_slice(&(cap.slices.len() as u32).to_le_bytes());
    for s in &cap.slices {
        m.push(s.kind);
        m.push(s.os_mask);
        m.extend_from_slice(&(s.bytes.len() as u64).to_le_bytes());
        m.extend_from_slice(&s.blake3);
        m.extend_from_slice(&s.bytes);
    }
    m
}

pub fn encode_hplug_v3(cap: &UniversalCapsule, sign_seed: Option<&[u8; 32]>) -> Vec<u8> {
    let msg = build_v3_signing_msg(cap);
    let (signed_flag, pubkey, sig) = if let Some(seed) = sign_seed {
        let (pk, _) = super::crypto::ed25519::keypair_from_seed(seed);
        (1u8, pk, super::crypto::ed25519::sign(seed, &msg))
    } else {
        let digest = crate::blake3::hash_bytes(&msg);
        let mut s = [0u8; 64];
        s[0..32].copy_from_slice(&digest);
        (0u8, [0u8; 32], s)
    };
    let mut out = Vec::with_capacity(HEADER_LEN_V3 + cap.slices.len() * DIR_ENTRY_LEN_V3 + 1024);
    out.extend_from_slice(HPLUG_MAGIC_V3);
    out.extend_from_slice(&cap.cap_mask.to_le_bytes());
    out.extend_from_slice(&cap.abi_hash);
    out.extend_from_slice(&(cap.slices.len() as u32).to_le_bytes());
    out.extend_from_slice(&[signed_flag, 0, 0, 0]);
    out.extend_from_slice(&pubkey);
    out.extend_from_slice(&sig);
    for s in &cap.slices {
        out.extend_from_slice(&[s.kind, s.os_mask, 0, 0]);
        out.extend_from_slice(&(s.bytes.len() as u64).to_le_bytes());
        out.extend_from_slice(&s.blake3);
    }
    for s in &cap.slices {
        out.extend_from_slice(&s.bytes);
    }
    out
}

fn read_arr32(b: &[u8], off: usize) -> [u8; 32] {
    b.get(off..off + 32).and_then(|s| s.try_into().ok()).unwrap_or([0; 32])
}
fn read_u32_le(b: &[u8], off: usize) -> u32 {
    u32::from_le_bytes(b.get(off..off + 4).and_then(|s| s.try_into().ok()).unwrap_or([0; 4]))
}
fn read_u64_le(b: &[u8], off: usize) -> u64 {
    u64::from_le_bytes(b.get(off..off + 8).and_then(|s| s.try_into().ok()).unwrap_or([0; 8]))
}

pub fn decode_and_verify_hplug_v3(
    bytes: &[u8],
    expected_abi: Option<&[u8; 32]>,
    expected_pk: Option<&[u8; 32]>,
) -> Result<UniversalCapsule, String> {
    if bytes.len() < HEADER_LEN_V3 || bytes.get(0..8) != Some(HPLUG_MAGIC_V3.as_slice()) {
        return Err("invalid v3 capsule header".to_string());
    }
    if bytes[48] > 1 || bytes[49..52] != [0, 0, 0] {
        return Err("v3 capsule invalid header flags or reserved bytes".to_string());
    }
    let (cap_mask, abi_hash, count) = (read_u32_le(bytes, 8), read_arr32(bytes, 12), read_u32_le(bytes, 44) as usize);
    let signed_flag = bytes[48];
    let pubkey = read_arr32(bytes, 52);
    let mut sig = [0u8; 64];
    if let Some(s) = bytes.get(84..148) { sig.copy_from_slice(s); }
    if expected_pk.is_some_and(|exp| signed_flag == 0 || exp != &pubkey) {
        return Err("v3 capsule signer pubkey is not trusted".to_string());
    }
    if count == 0 { return Err("v3 capsule has no slices".to_string()); }
    if count > 1024 { return Err("v3 capsule slice count exceeds limit".to_string()); }
    let dir_bytes = count.checked_mul(DIR_ENTRY_LEN_V3).ok_or("v3 dir overflow")?;
    let dir_end = HEADER_LEN_V3.checked_add(dir_bytes).ok_or("v3 dir overflow")?;
    if bytes.len() < dir_end { return Err("v3 capsule directory truncated".to_string()); }
    let slices = parse_v3_slices(bytes, count, dir_end)?;
    let cap = UniversalCapsule { cap_mask, abi_hash, slices, pubkey: (signed_flag != 0).then_some(pubkey) };
    verify_v3_auth(&cap, signed_flag, &pubkey, &sig, expected_abi)?;
    Ok(cap)
}

fn parse_v3_slices(bytes: &[u8], count: usize, dir_end: usize) -> Result<Vec<CapsuleSlice>, String> {
    let mut slices = Vec::with_capacity(count);
    let mut cursor = dir_end;
    for i in 0..count {
        let eoff = HEADER_LEN_V3 + i * DIR_ENTRY_LEN_V3;
        if bytes[eoff + 2] != 0 || bytes[eoff + 3] != 0 {
            return Err("v3 capsule non-zero reserved directory bytes".to_string());
        }
        let len = usize::try_from(read_u64_le(bytes, eoff + 4)).map_err(|_| "v3 slice length overflow")?;
        let blake3 = read_arr32(bytes, eoff + 12);
        let end = cursor.checked_add(len).ok_or("v3 slice length overflow")?;
        let payload = bytes.get(cursor..end).ok_or("v3 slice payload truncated")?.to_vec();
        if !super::crypto::constant_time_eq(&crate::blake3::hash_bytes(&payload), &blake3) {
            return Err("v3 capsule slice BLAKE3 integrity mismatch".to_string());
        }
        slices.push(CapsuleSlice { kind: bytes[eoff], os_mask: bytes[eoff + 1], blake3, bytes: payload });
        cursor = end;
    }
    if cursor != bytes.len() { return Err("v3 capsule trailing bytes mismatch".to_string()); }
    Ok(slices)
}

fn verify_v3_auth(
    cap: &UniversalCapsule, signed_flag: u8, pubkey: &[u8; 32], sig: &[u8; 64], expected_abi: Option<&[u8; 32]>,
) -> Result<(), String> {
    let msg = build_v3_signing_msg(cap);
    if signed_flag != 0 {
        if !super::crypto::ed25519::verify(pubkey, &msg, sig) {
            return Err("v3 capsule Ed25519 signature verification failed".to_string());
        }
    } else if pubkey != &[0u8; 32] || !super::crypto::constant_time_eq(&sig[32..64], &[0u8; 32])
        || !super::crypto::constant_time_eq(&crate::blake3::hash_bytes(&msg), &sig[0..32]) {
        return Err("v3 capsule BLAKE3 digest or padding verification failed".to_string());
    }
    if expected_abi.is_some_and(|exp| exp != &cap.abi_hash) {
        return Err("v3 capsule ABI hash mismatch".to_string());
    }
    Ok(())
}

pub fn decode_v3_with_env_trust(bytes: &[u8], expected_abi: Option<&[u8; 32]>) -> Result<UniversalCapsule, String> {
    let pk = resolve_env_trusted_pubkey()?;
    decode_and_verify_hplug_v3(bytes, expected_abi, pk.as_ref())
}

pub fn select_slice_for_host(cap: &UniversalCapsule) -> Option<SelectedSlice> {
    let (arch, os) = (host_arch_id(), host_os_mask());
    if arch != 0 {
        if let Some(s) = cap.slices.iter().find(|s| s.kind == arch && (s.os_mask == OS_ANY || (s.os_mask & os) != 0)) {
            return Some(SelectedSlice { kind: s.kind, bytes: s.bytes.clone() });
        }
    }
    cap.slices.iter().find(|s| s.kind == ARCH_WASM32).map(|s| SelectedSlice { kind: s.kind, bytes: s.bytes.clone() })
}

pub fn exec_wasm_plugin_i64(wasm: &[u8], method: &str, a0: i64, a1: i64) -> i64 {
    match crate::codegen::wasm32::validate_and_run_wasm(wasm, method, &[a0, a1]) {
        Ok(out) => out.ret.unwrap_or(out.exit_code as i64),
        Err(_) => -1,
    }
}
