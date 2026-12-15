// SPDX-License-Identifier: Apache-2.0

use std::io::{Read, Write};
use std::path::PathBuf;
use std::process::{Child, ExitStatus};
use std::time::{Duration, Instant};

use crate::rt::bytes_store::{alloc_bytes_buf, read_bytes_buf};
use crate::rt::crypto::hmac_sha256;
use crate::rt::plugin_os_ipc::{build_canonical_ipc_header, generate_prov_key, spawn_isolated_worker};
use crate::rt::plugin_rt::get_plugin_blob;
use crate::rt::plugin_sandbox;

fn resolve_worker_exe() -> Option<PathBuf> {
    if let Some(p) = std::env::var_os("HELO_SANDBOX_WORKER_BIN").filter(|s| !s.is_empty()) {
        let pb = PathBuf::from(p);
        if pb.is_file() { return Some(pb); }
    }
    let cur = std::env::current_exe().ok()?;
    let stem = cur.file_stem().and_then(|s| s.to_str()).unwrap_or("");
    if matches!(stem, "helo" | "helo-host") { return Some(cur); }
    let target_dir = cur.parent()?.parent()?;
    for name in ["helo", "helo-host", "helo.exe", "helo-host.exe"] {
        let cand = target_dir.join(name);
        if cand.is_file() { return Some(cand); }
    }
    None
}

fn encode_worker_req(
    limits: (u32, i64, i64), method: &str, input: &[u8], blob: &[u8], prov_key: &[u8; 32],
) -> Result<Vec<u8>, String> {
    let (cap_mask, max_ticks, max_bytes) = limits;
    const MAX_METHOD_BYTES: usize = 4096;
    const MAX_PART_BYTES: usize = 32 * 1024 * 1024;
    const MAX_TOTAL_BODY: usize = 64 * 1024 * 1024;
    if method.len() > MAX_METHOD_BYTES || input.len() > MAX_PART_BYTES || blob.len() > MAX_PART_BYTES {
        return Err("SandboxError: request exceeds limit".into());
    }
    let total_body = method.len().checked_add(input.len()).and_then(|v| v.checked_add(blob.len()))
        .filter(|&n| n <= MAX_TOTAL_BODY)
        .ok_or_else(|| "SandboxError: request exceeds limit".to_string())?;
    let to_u32 = |n: usize| u32::try_from(n).map_err(|_| "SandboxError: request exceeds limit".to_string());
    let (m_u32, in_u32, b_u32) = (to_u32(method.len())?, to_u32(input.len())?, to_u32(blob.len())?);
    let mut req = Vec::with_capacity(64 + total_body);
    req.extend_from_slice(&build_canonical_ipc_header(cap_mask, max_ticks, max_bytes, m_u32, in_u32, b_u32));
    req.extend_from_slice(method.as_bytes());
    req.extend_from_slice(input);
    req.extend_from_slice(blob);
    let mac = hmac_sha256(prov_key, &req);
    req.extend_from_slice(&mac);
    Ok(req)
}

fn evaluate_footprint_sample(sample: Result<Option<u64>, i32>, mem_cap: u64, probe_failures: &mut u32) -> Result<(), String> {
    match sample {
        Ok(Some(fp)) if fp > mem_cap => Err("SandboxKilled: worker physical memory limit exceeded".into()),
        Ok(_) => { *probe_failures = 0; Ok(()) }
        Err(errno) => {
            *probe_failures += 1;
            if *probe_failures >= 3 {
                Err(format!("SandboxError: macOS footprint probe failed (errno {errno})"))
            } else { Ok(()) }
        }
    }
}

fn wait_with_deadline(child: &mut Child, max_ticks: i64, max_bytes: i64) -> Result<ExitStatus, String> {
    let wall_secs = ((max_ticks.max(1) / 500_000).clamp(2, 30) + 2) as u64;
    let mem_cap = (384u64 * 1024 * 1024).saturating_add((max_bytes.max(0) as u64).clamp(16 * 1024 * 1024, 512 * 1024 * 1024));
    let deadline = Instant::now() + Duration::from_secs(wall_secs);
    let mut probe_failures = 0u32;
    while Instant::now() < deadline {
        match child.try_wait() {
            Ok(Some(status)) => return Ok(status),
            Ok(None) => {
                let sample = crate::rt::plugin_os_sandbox::child_phys_footprint_bytes(child.id());
                if sample.is_err() {
                    if let Ok(Some(status)) = child.try_wait() { return Ok(status); }
                }
                if let Err(msg) = evaluate_footprint_sample(sample, mem_cap, &mut probe_failures) {
                    let _ = child.kill();
                    let _ = child.wait();
                    return Err(msg);
                }
                std::thread::sleep(Duration::from_millis(5));
            }
            Err(e) => return Err(format!("SandboxError: worker wait failed: {e}")),
        }
    }
    let _ = child.kill();
    let _ = child.wait();
    Err("SandboxKilled: worker wall-clock timeout".to_string())
}

fn decode_worker_reply(status: ExitStatus, stdout: &[u8]) -> u64 {
    if !status.success() || stdout.len() < 5 {
        plugin_sandbox::set_last_trap(format!("SandboxKilled: worker exited with {:?}", status));
        return 0;
    }
    let len = u32::from_le_bytes([stdout[1], stdout[2], stdout[3], stdout[4]]) as usize;
    let Some(end) = 5usize.checked_add(len) else {
        plugin_sandbox::set_last_trap("SandboxError: malformed worker reply length".into());
        return 0;
    };
    let Some(slice) = stdout.get(5..end) else {
        plugin_sandbox::set_last_trap("SandboxError: truncated worker reply".into());
        return 0;
    };
    if stdout.len() != end {
        plugin_sandbox::set_last_trap("SandboxError: malformed worker reply trailing bytes".into());
        return 0;
    }
    match stdout[0] {
        1 => alloc_bytes_buf(slice.to_vec()),
        0 => { plugin_sandbox::set_last_trap(String::from_utf8_lossy(slice).into_owned()); 0 }
        _ => { plugin_sandbox::set_last_trap("SandboxError: invalid worker reply status".into()); 0 }
    }
}

fn spawn_reply_reader<R: Read + Send + 'static>(r: R, cap: u64) -> std::thread::JoinHandle<Vec<u8>> {
    std::thread::spawn(move || { let mut buf = Vec::new(); let _ = r.take(cap).read_to_end(&mut buf); buf })
}

fn run_worker_io(
    child: &mut Child, req: Vec<u8>, max_ticks: i64, max_bytes: i64,
) -> Result<(ExitStatus, Vec<u8>), String> {
    let cap = 5u64.saturating_add((max_bytes.max(65_536) as u64).min(64 * 1024 * 1024));
    let out_reader = child.stderr.take().map(|err| spawn_reply_reader(err, cap));
    let in_writer = child.stdin.take().map(|mut stdin| {
        std::thread::spawn(move || { let _ = stdin.write_all(&req); })
    });
    let status = wait_with_deadline(child, max_ticks, max_bytes);
    if let Some(h) = in_writer { let _ = h.join(); }
    let reply = out_reader.and_then(|h| h.join().ok()).unwrap_or_default();
    status.map(|s| (s, reply))
}

pub fn call_plugin_isolated(handle: u64, method: &str, payload_h: u64, max_ticks: i64, max_bytes: i64) -> u64 {
    let Some((blob, cap_mask)) = get_plugin_blob(handle) else {
        plugin_sandbox::set_last_trap("SandboxError: isolated worker requires native JIT plugin".into());
        return 0;
    };
    let eff_caps = cap_mask & crate::rt::get_allowed_rt_mask();
    let Some(exe) = resolve_worker_exe() else {
        plugin_sandbox::set_last_trap("SandboxError: helo worker binary not found".into());
        return 0;
    };
    let mut prov_key = match generate_prov_key() {
        Ok(k) => k,
        Err(msg) => { plugin_sandbox::set_last_trap(msg); return 0; }
    };
    let req = encode_worker_req((eff_caps, max_ticks, max_bytes), method, &read_bytes_buf(payload_h), &blob, &prov_key);
    let child_res = req.as_ref().ok().map(|_| spawn_isolated_worker(exe, &prov_key));
    prov_key.fill(0);
    std::sync::atomic::compiler_fence(std::sync::atomic::Ordering::SeqCst);
    let req = match req {
        Ok(r) => r,
        Err(msg) => { plugin_sandbox::set_last_trap(msg); return 0; }
    };
    let Some(Ok(mut child)) = child_res else {
        plugin_sandbox::set_last_trap("SandboxError: failed to spawn isolated worker".into());
        return 0;
    };
    match run_worker_io(&mut child, req, max_ticks, max_bytes) {
        Ok((status, reply)) => decode_worker_reply(status, &reply),
        Err(msg) => { plugin_sandbox::set_last_trap(msg); 0 }
    }
}

#[cfg(test)]
mod tests {
    use super::evaluate_footprint_sample;
    #[test]
    fn macos_footprint_watchdog_fails_closed_on_persistent_probe_errors() {
        let mut fails = 0u32;
        assert!(evaluate_footprint_sample(Err(1), 1024, &mut fails).is_ok());
        assert_eq!(fails, 1);
        assert!(evaluate_footprint_sample(Ok(Some(512)), 1024, &mut fails).is_ok());
        assert_eq!(fails, 0);
        assert!(evaluate_footprint_sample(Err(22), 1024, &mut fails).is_ok());
        assert!(evaluate_footprint_sample(Err(22), 1024, &mut fails).is_ok());
        let err = evaluate_footprint_sample(Err(22), 1024, &mut fails).expect_err("must fail closed");
        assert!(err.contains("footprint probe failed (errno 22)"), "got: {err}");
        let oom = evaluate_footprint_sample(Ok(Some(2048)), 1024, &mut fails).expect_err("must enforce cap");
        assert!(oom.contains("physical memory limit exceeded"), "got: {oom}");
    }
    #[test]
    fn worker_req_bounds_and_reply_validation() {
        assert!(super::encode_worker_req((0, 1, 1), &"m".repeat(4097), &[], &[], &[0u8; 32]).is_err());
        #[cfg(unix)]
        {
            use std::os::unix::process::ExitStatusExt;
            let ok = std::process::ExitStatus::from_raw(0);
            assert_eq!(super::decode_worker_reply(ok, &[1, 1, 0, 0, 0, 9, 99]), 0);
            assert_eq!(super::decode_worker_reply(ok, &[2, 0, 0, 0, 0]), 0);
        }
    }
}
