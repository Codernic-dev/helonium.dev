// SPDX-License-Identifier: Apache-2.0

use std::io::{Read, Write};
use std::path::PathBuf;
use std::process::{Child, Command, Stdio};

use crate::rt::crypto::{constant_time_eq, hmac_sha256};

pub(crate) struct WorkerRequest {
    pub cap_mask: u32,
    pub max_ticks: i64,
    pub max_bytes: i64,
    pub m_len: usize,
    pub in_len: usize,
    pub body: Vec<u8>,
    pub mac: [u8; 32],
}

pub(crate) const MAX_WORKER_REPLY_BYTES: usize = 64 * 1024 * 1024;

pub(crate) fn write_reply_frame_bounded(out: &mut impl Write, ok: u8, payload: &[u8], max_bytes: usize) -> i32 {
    let (status, body) = match u32::try_from(payload.len()) {
        Ok(_) if payload.len() <= max_bytes => (ok, payload),
        _ => (0u8, b"SandboxError: worker reply exceeds limit".as_slice()),
    };
    let len_u32 = u32::try_from(body.len()).unwrap_or(0);
    let mut hdr = [0u8; 5];
    hdr[0] = status;
    hdr[1..5].copy_from_slice(&len_u32.to_le_bytes());
    if out.write_all(&hdr).is_err() || out.write_all(body).is_err() || out.flush().is_err() {
        return 1;
    }
    0
}

pub(crate) fn write_worker_reply(ok: u8, payload: &[u8]) -> i32 {
    if std::env::var_os("HELO_SANDBOX_IPC_FD").as_deref() == Some(std::ffi::OsStr::new("2")) {
        let mut stderr = std::io::stderr().lock();
        return write_reply_frame_bounded(&mut stderr, ok, payload, MAX_WORKER_REPLY_BYTES);
    }
    let mut stdout = std::io::stdout().lock();
    write_reply_frame_bounded(&mut stdout, ok, payload, MAX_WORKER_REPLY_BYTES)
}

pub(crate) fn generate_prov_key() -> Result<[u8; 32], String> {
    #[cfg(unix)]
    {
        let mut key = [0u8; 32];
        let mut f = std::fs::File::open("/dev/urandom")
            .map_err(|e| format!("SandboxError: CSPRNG open failed: {e}"))?;
        f.read_exact(&mut key)
            .map_err(|e| format!("SandboxError: CSPRNG read failed: {e}"))?;
        Ok(key)
    }
    #[cfg(windows)]
    {
        #[link(name = "bcrypt")]
        extern "system" { fn BCryptGenRandom(h_alg: isize, pb_buffer: *mut u8, cb_buffer: u32, dw_flags: u32) -> i32; }
        const BCRYPT_USE_SYSTEM_PREFERRED_RNG: u32 = 0x0000_0002;
        let mut key = [0u8; 32];
        let st = unsafe { BCryptGenRandom(0, key.as_mut_ptr(), key.len() as u32, BCRYPT_USE_SYSTEM_PREFERRED_RNG) };
        if st != 0 { return Err(format!("SandboxError: BCryptGenRandom failed: status {st:#x}")); }
        Ok(key)
    }
    #[cfg(not(any(unix, windows)))]
    { Err("SandboxError: no OS CSPRNG available on this target".into()) }
}

pub(crate) fn encode_hex_32(bytes: &[u8; 32]) -> String {
    const HEX: &[u8; 16] = b"0123456789abcdef";
    let mut out = String::with_capacity(64);
    for &b in bytes {
        out.push(HEX[(b >> 4) as usize] as char);
        out.push(HEX[(b & 0x0f) as usize] as char);
    }
    out
}

pub(crate) fn decode_hex_32(s: &str) -> Option<[u8; 32]> {
    let bytes = s.as_bytes();
    if bytes.len() != 64 { return None; }
    let mut out = [0u8; 32];
    for (i, dst) in out.iter_mut().enumerate() {
        let hi = (bytes[i * 2] as char).to_digit(16)? as u8;
        let lo = (bytes[i * 2 + 1] as char).to_digit(16)? as u8;
        *dst = (hi << 4) | lo;
    }
    Some(out)
}

pub(crate) fn decode_and_zeroize_hex_32(s: String) -> Option<[u8; 32]> {
    let decoded = decode_hex_32(&s);
    let mut raw = s.into_bytes();
    crate::rt::crypto::zeroize::zeroize_bytes(&mut raw);
    decoded
}

pub(crate) fn build_canonical_ipc_header(
    cap_mask: u32, max_ticks: i64, max_bytes: i64, m_len: u32, in_len: u32, b_len: u32,
) -> [u8; 32] {
    let mut hdr = [0u8; 32];
    hdr[0..4].copy_from_slice(&cap_mask.to_le_bytes());
    hdr[4..12].copy_from_slice(&max_ticks.max(0).to_le_bytes());
    hdr[12..20].copy_from_slice(&max_bytes.max(0).to_le_bytes());
    hdr[20..24].copy_from_slice(&m_len.to_le_bytes());
    hdr[24..28].copy_from_slice(&in_len.to_le_bytes());
    hdr[28..32].copy_from_slice(&b_len.to_le_bytes());
    hdr
}

pub(crate) fn verify_worker_provenance(prov_key: &[u8; 32], req: &WorkerRequest) -> bool {
    let Some(b_len) = req.m_len.checked_add(req.in_len).and_then(|s| req.body.len().checked_sub(s)) else {
        return false;
    };
    let (Ok(m_u32), Ok(in_u32), Ok(b_u32)) =
        (u32::try_from(req.m_len), u32::try_from(req.in_len), u32::try_from(b_len))
    else {
        return false;
    };
    let hdr = build_canonical_ipc_header(req.cap_mask, req.max_ticks, req.max_bytes, m_u32, in_u32, b_u32);
    let mut canonical = Vec::with_capacity(32 + req.body.len());
    canonical.extend_from_slice(&hdr);
    canonical.extend_from_slice(&req.body);
    let expected = hmac_sha256(prov_key, &canonical);
    constant_time_eq(&expected, &req.mac)
}

pub(crate) fn spawn_isolated_worker(exe: PathBuf, prov_key: &[u8; 32]) -> std::io::Result<Child> {
    let mut cmd = Command::new(exe);
    let hex_key = encode_hex_32(prov_key);
    cmd.env_clear()
        .env("HELO_SANDBOX_WORKER", "1")
        .env("HELO_SANDBOX_IPC_FD", "2")
        .env("HELO_SANDBOX_PROV_KEY", &hex_key);
    let mut key_bytes = hex_key.into_bytes();
    crate::rt::crypto::zeroize::zeroize_bytes(&mut key_bytes);
    #[cfg(windows)]
    for key in ["SystemRoot", "WINDIR"] {
        if let Some(val) = std::env::var_os(key) {
            cmd.env(key, val);
        }
    }
    cmd.stdin(Stdio::piped()).stdout(Stdio::null()).stderr(Stdio::piped()).spawn()
}

pub(crate) fn read_bounded_worker_request() -> Result<WorkerRequest, &'static [u8]> {
    const MAX_METHOD_BYTES: usize = 4096;
    const MAX_PART_BYTES: usize = 32 * 1024 * 1024;
    const MAX_TOTAL_BODY: usize = 64 * 1024 * 1024;
    let mut stdin = std::io::stdin().lock();
    let mut hdr = [0u8; 32];
    if stdin.read_exact(&mut hdr).is_err() { return Err(b"SandboxError: invalid worker request"); }
    let cap_mask = u32::from_le_bytes([hdr[0], hdr[1], hdr[2], hdr[3]]);
    let max_ticks = i64::from_le_bytes([hdr[4], hdr[5], hdr[6], hdr[7], hdr[8], hdr[9], hdr[10], hdr[11]]).max(0);
    let max_bytes = i64::from_le_bytes([hdr[12], hdr[13], hdr[14], hdr[15], hdr[16], hdr[17], hdr[18], hdr[19]]).max(0);
    let m_len = usize::try_from(u32::from_le_bytes([hdr[20], hdr[21], hdr[22], hdr[23]])).unwrap_or(usize::MAX);
    let in_len = usize::try_from(u32::from_le_bytes([hdr[24], hdr[25], hdr[26], hdr[27]])).unwrap_or(usize::MAX);
    let b_len = usize::try_from(u32::from_le_bytes([hdr[28], hdr[29], hdr[30], hdr[31]])).unwrap_or(usize::MAX);
    if m_len > MAX_METHOD_BYTES || in_len > MAX_PART_BYTES || b_len > MAX_PART_BYTES {
        return Err(b"SandboxError: request exceeds limit");
    }
    let total_body = match m_len.checked_add(in_len).and_then(|v| v.checked_add(b_len)) {
        Some(n) if n <= MAX_TOTAL_BODY => n,
        _ => return Err(b"SandboxError: request exceeds limit"),
    };
    let mut body = vec![0u8; total_body];
    if stdin.read_exact(&mut body).is_err() { return Err(b"SandboxError: request size mismatch"); }
    let mut mac = [0u8; 32];
    if stdin.read_exact(&mut mac).is_err() { return Err(b"SandboxError: request size mismatch"); }
    let mut tail = Vec::new();
    if !matches!(stdin.take(1).read_to_end(&mut tail), Ok(0)) {
        return Err(b"SandboxError: request size mismatch");
    }
    Ok(WorkerRequest { cap_mask, max_ticks, max_bytes, m_len, in_len, body, mac })
}

#[cfg(test)]
mod tests {
    use super::write_reply_frame_bounded;

    #[test]
    fn write_reply_frame_rejects_oversized_payload_without_truncation() {
        let mut buf = Vec::new();
        assert_eq!(write_reply_frame_bounded(&mut buf, 1, b"hello", 16), 0);
        assert_eq!(&buf[..5], &[1, 5, 0, 0, 0]);
        assert_eq!(&buf[5..], b"hello");

        let mut err_buf = Vec::new();
        assert_eq!(write_reply_frame_bounded(&mut err_buf, 1, &[7u8; 32], 16), 0);
        assert_eq!(err_buf[0], 0);
        let len = u32::from_le_bytes([err_buf[1], err_buf[2], err_buf[3], err_buf[4]]) as usize;
        assert_eq!(&err_buf[5..5 + len], b"SandboxError: worker reply exceeds limit");
        let bad = super::WorkerRequest {
            cap_mask: 0, max_ticks: 1, max_bytes: 1, m_len: usize::MAX, in_len: 1, body: vec![0; 4], mac: [0; 32],
        };
        assert!(!super::verify_worker_provenance(&[1u8; 32], &bad));
    }
}
