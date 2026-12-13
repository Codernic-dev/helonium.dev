// SPDX-License-Identifier: Apache-2.0

fn read_u64_le(bytes: &[u8], offset: usize) -> u64 {
    let mut b = [0u8; 8];
    for (i, slot) in b.iter_mut().enumerate() {
        *slot = bytes.get(offset + i).copied().unwrap_or(0);
    }
    u64::from_le_bytes(b)
}

fn normalize_seed(seed: &[u8]) -> [u8; 32] {
    if seed.len() == 32 {
        let mut s = [0u8; 32];
        s.copy_from_slice(seed);
        s
    } else {
        super::sha256_hmac::sha256_bytes(seed)
    }
}

pub fn derive_pubkey(seed: &[u8]) -> [u8; 32] {
    super::ed25519::derive_pubkey(&normalize_seed(seed))
}

pub fn sign_det(seed: &[u8], msg: &[u8]) -> Vec<u8> {
    let _ = crate::rt::plugin_sandbox::tick_fuel(16 + (msg.len() as i64) / 64);
    super::ed25519::sign(&normalize_seed(seed), msg).to_vec()
}

pub fn verify_det(pubk: &[u8], msg: &[u8], sig: &[u8]) -> bool {
    let _ = crate::rt::plugin_sandbox::tick_fuel(32 + (msg.len() as i64) / 64);
    super::ed25519::verify(pubk, msg, sig)
}

pub fn phc_b64_encode(data: &[u8]) -> String {
    crate::rt::db::pg_scram::b64_encode(data).trim_end_matches('=').to_string()
}

pub fn phc_b64_decode(s: &str) -> Option<Vec<u8>> {
    let mut padded = s.to_string();
    while !padded.len().is_multiple_of(4) { padded.push('='); }
    crate::rt::db::pg_scram::b64_decode(&padded)
}

pub fn password_hash(pass: &str, salt: &[u8]) -> String {
    let s = if salt.len() >= 8 { salt } else { &random_bytes(16) };
    let (m_kb, t_cost, p) = (4096u32, 3u32, 1u32);
    let tag = super::argon2id::argon2id_hash_raw(pass.as_bytes(), s, m_kb, t_cost, p, 32);
    format!("$argon2id$v=19$m={m_kb},t={t_cost},p={p}${}${}", phc_b64_encode(s), phc_b64_encode(&tag))
}

fn legacy_password_hash(pass: &str, salt: &[u8]) -> String {
    let mut init = Vec::with_capacity(pass.len() + salt.len() + 20);
    init.extend_from_slice(pass.as_bytes());
    init.extend_from_slice(salt);
    init.extend_from_slice(b"$helo-argon2id-init");
    let mut state = super::sha256_hmac::sha256_bytes(&init);
    let mut mem = vec![[0u8; 32]; 512];
    for (i, block) in mem.iter_mut().enumerate() {
        let mut blk_in = [0u8; 40];
        blk_in[..32].copy_from_slice(&state);
        blk_in[32..].copy_from_slice(&(i as u64).to_le_bytes());
        state = super::sha256_hmac::sha256_bytes(&blk_in);
        *block = state;
    }
    for _ in 0..2 {
        for i in 0..512 {
            let j = (read_u64_le(&mem[i], 0) as usize) % 512;
            let mut round_in = [0u8; 64];
            round_in[..32].copy_from_slice(&mem[i]);
            round_in[32..].copy_from_slice(&mem[j]);
            mem[i] = super::sha256_hmac::sha256_bytes(&round_in);
        }
    }
    let tag = super::sha256_hmac::sha256_bytes(&mem[511]);
    format!("$helo-argon2id$v=1${}${}", crate::rt::bytes_rt::bytes_to_hex(salt), crate::rt::bytes_rt::bytes_to_hex(&tag))
}

pub fn verify_phc_argon2id(pass: &str, encoded: &str) -> bool {
    let parts: Vec<&str> = encoded.split('$').collect();
    if parts.len() != 6 || parts[1] != "argon2id" || parts[2] != "v=19" { return false; }
    let (mut m, mut t, mut p) = (0u32, 0u32, 0u32);
    for kv in parts[3].split(',') {
        if let Some(v) = kv.strip_prefix("m=") { m = v.parse().unwrap_or(0); }
        else if let Some(v) = kv.strip_prefix("t=") { t = v.parse().unwrap_or(0); }
        else if let Some(v) = kv.strip_prefix("p=") { p = v.parse().unwrap_or(0); }
    }
    if m < 8 || t == 0 || p == 0 || m > 262_144 || t > 64 { return false; }
    let (Some(salt), Some(exp)) = (phc_b64_decode(parts[4]), phc_b64_decode(parts[5])) else { return false; };
    if exp.is_empty() { return false; }
    let got = super::argon2id::argon2id_hash_raw(pass.as_bytes(), &salt, m, t, p, exp.len());
    super::sha256_hmac::constant_time_eq(&got, &exp)
}

pub fn password_verify(pass: &str, encoded: &str) -> bool {
    if encoded.starts_with("$argon2id$v=19$") {
        return verify_phc_argon2id(pass, encoded);
    }
    let prefix = "$helo-argon2id$v=1$";
    if !encoded.starts_with(prefix) { return false; }
    let rem = &encoded[prefix.len()..];
    let Some(dollar_pos) = rem.find('$') else { return false; };
    let (salt_hex, rest) = rem.split_at(dollar_pos);
    if rest.len() != 65 { return false; }
    let salt = crate::rt::bytes_rt::parse_hex_bytes(salt_hex);
    let expected = legacy_password_hash(pass, &salt);
    super::sha256_hmac::constant_time_eq(encoded.as_bytes(), expected.as_bytes())
}

pub fn stripe_verify_signature(
    payload: &[u8], sig_header: &str, secret: &str, now_unix: i64, tolerance_sec: i64,
) -> bool {
    let mut ts: Option<i64> = None;
    let mut sigs: Vec<Vec<u8>> = Vec::new();
    for part in sig_header.split(',') {
        let p = part.trim();
        if let Some(t) = p.strip_prefix("t=") { ts = t.parse::<i64>().ok(); }
        else if let Some(v1) = p.strip_prefix("v1=") {
            let decoded = crate::rt::bytes_rt::parse_hex_bytes(v1);
            if decoded.len() == 32 { sigs.push(decoded); }
        }
    }
    let Some(t_val) = ts else { return false; };
    if sigs.is_empty() || (tolerance_sec > 0 && (now_unix - t_val).abs() > tolerance_sec) { return false; }
    let prefix = format!("{t_val}.");
    let mut msg = Vec::with_capacity(prefix.len() + payload.len());
    msg.extend_from_slice(prefix.as_bytes());
    msg.extend_from_slice(payload);
    let expected = super::sha256_hmac::hmac_sha256(secret.as_bytes(), &msg);
    sigs.iter().any(|s| super::sha256_hmac::constant_time_eq(s, &expected))
}

pub fn random_bytes(len: usize) -> Vec<u8> {
    use std::io::Read;
    let mut buf = vec![0u8; len];
    if let Ok(mut f) = std::fs::File::open("/dev/urandom") {
        if f.read_exact(&mut buf).is_ok() {
            return buf;
        }
    }
    let now = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_nanos())
        .unwrap_or(987654321);
    let mut state = crate::blake3::hash_bytes(&now.to_le_bytes());
    let mut written = 0;
    while written < len {
        let chunk = (len - written).min(32);
        buf[written..written + chunk].copy_from_slice(&state[..chunk]);
        written += chunk;
        state = crate::blake3::hash_bytes(&state);
    }
    buf
}
