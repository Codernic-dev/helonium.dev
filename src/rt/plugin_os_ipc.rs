// SPDX-License-Identifier: Apache-2.0

use std::io::{Read, Write};

pub(crate) type WorkerRequest = (u32, i64, i64, usize, usize, Vec<u8>);

pub(crate) fn write_worker_reply(ok: u8, payload: &[u8]) -> i32 {
    let mut out = Vec::with_capacity(5 + payload.len());
    out.push(ok);
    out.extend_from_slice(&(payload.len() as u32).to_le_bytes());
    out.extend_from_slice(payload);
    let mut stdout = std::io::stdout().lock();
    let _ = stdout.write_all(&out);
    let _ = stdout.flush();
    0
}

pub(crate) fn read_bounded_worker_request() -> Result<WorkerRequest, &'static [u8]> {
    const MAX_METHOD_BYTES: usize = 4096;
    const MAX_PART_BYTES: usize = 32 * 1024 * 1024;
    const MAX_TOTAL_BODY: usize = 64 * 1024 * 1024;
    let mut stdin = std::io::stdin().lock();
    let mut hdr = [0u8; 32];
    if stdin.read_exact(&mut hdr).is_err() { return Err(b"SandboxError: invalid worker request"); }
    let cap_mask = u32::from_le_bytes([hdr[0], hdr[1], hdr[2], hdr[3]]);
    let max_ticks = i64::from_le_bytes([hdr[4], hdr[5], hdr[6], hdr[7], hdr[8], hdr[9], hdr[10], hdr[11]]);
    let max_bytes = i64::from_le_bytes([hdr[12], hdr[13], hdr[14], hdr[15], hdr[16], hdr[17], hdr[18], hdr[19]]);
    let m_len = u32::from_le_bytes([hdr[20], hdr[21], hdr[22], hdr[23]]) as usize;
    let in_len = u32::from_le_bytes([hdr[24], hdr[25], hdr[26], hdr[27]]) as usize;
    let b_len = u32::from_le_bytes([hdr[28], hdr[29], hdr[30], hdr[31]]) as usize;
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
