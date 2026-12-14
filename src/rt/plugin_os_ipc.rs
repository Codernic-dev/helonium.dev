// SPDX-License-Identifier: Apache-2.0

use std::io::{Read, Write};
use std::path::PathBuf;
use std::process::{Child, Command, Stdio};

pub(crate) type WorkerRequest = (u32, i64, i64, usize, usize, Vec<u8>);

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

pub(crate) fn spawn_isolated_worker(exe: PathBuf) -> std::io::Result<Child> {
    let mut cmd = Command::new(exe);
    cmd.env_clear()
        .env("HELO_SANDBOX_WORKER", "1")
        .env("HELO_SANDBOX_IPC_FD", "2");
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
    let mut tail = Vec::new();
    if !matches!(stdin.take(1).read_to_end(&mut tail), Ok(0)) {
        return Err(b"SandboxError: request size mismatch");
    }
    Ok((cap_mask, max_ticks, max_bytes, m_len, in_len, body))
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
    }
}
