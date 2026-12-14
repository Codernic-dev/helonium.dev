// SPDX-License-Identifier: Apache-2.0

use std::io::{Read, Write};
use std::path::PathBuf;
use std::process::{Child, Command, ExitStatus, Stdio};
use std::time::{Duration, Instant};

use crate::rt::bytes_store::{alloc_bytes_buf, read_bytes_buf};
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

fn encode_worker_req(cap_mask: u32, max_ticks: i64, max_bytes: i64, method: &str, input: &[u8], blob: &[u8]) -> Vec<u8> {
    let mut req = Vec::with_capacity(32 + method.len() + input.len() + blob.len());
    req.extend_from_slice(&cap_mask.to_le_bytes());
    req.extend_from_slice(&max_ticks.max(0).to_le_bytes());
    req.extend_from_slice(&max_bytes.max(0).to_le_bytes());
    req.extend_from_slice(&(method.len() as u32).to_le_bytes());
    req.extend_from_slice(&(input.len() as u32).to_le_bytes());
    req.extend_from_slice(&(blob.len() as u32).to_le_bytes());
    req.extend_from_slice(method.as_bytes());
    req.extend_from_slice(input);
    req.extend_from_slice(blob);
    req
}

fn wait_with_deadline(child: &mut Child, max_ticks: i64, max_bytes: i64) -> Result<ExitStatus, String> {
    let wall_secs = ((max_ticks.max(1) / 500_000).clamp(2, 30) + 2) as u64;
    let mem_cap = (384u64 * 1024 * 1024).saturating_add((max_bytes.max(0) as u64).clamp(16 * 1024 * 1024, 512 * 1024 * 1024));
    let deadline = Instant::now() + Duration::from_secs(wall_secs);
    while Instant::now() < deadline {
        match child.try_wait() {
            Ok(Some(status)) => return Ok(status),
            Ok(None) => {
                if let Some(fp) = crate::rt::plugin_os_sandbox::child_phys_footprint_bytes(child.id()) {
                    if fp > mem_cap {
                        let _ = child.kill();
                        let _ = child.wait();
                        return Err("SandboxKilled: worker physical memory limit exceeded".into());
                    }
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
    if stdout[0] == 1 { alloc_bytes_buf(slice.to_vec()) } else {
        plugin_sandbox::set_last_trap(String::from_utf8_lossy(slice).into_owned());
        0
    }
}

pub fn call_plugin_isolated(handle: u64, method: &str, payload_h: u64, max_ticks: i64, max_bytes: i64) -> u64 {
    let Some((blob, cap_mask)) = get_plugin_blob(handle) else { return 0; };
    let Some(exe) = resolve_worker_exe() else {
        plugin_sandbox::set_last_trap("SandboxError: helo worker binary not found".into());
        return 0;
    };
    let req = encode_worker_req(cap_mask, max_ticks, max_bytes, method, &read_bytes_buf(payload_h), &blob);
    let Ok(mut child) = Command::new(exe).env("HELO_SANDBOX_WORKER", "1")
        .stdin(Stdio::piped()).stdout(Stdio::piped()).stderr(Stdio::null()).spawn() else {
        plugin_sandbox::set_last_trap("SandboxError: failed to spawn isolated worker".into());
        return 0;
    };
    let cap = 5u64.saturating_add((max_bytes.max(65_536) as u64).min(64 * 1024 * 1024));
    let out_reader = child.stdout.take().map(|out| {
        std::thread::spawn(move || { let mut buf = Vec::new(); let _ = out.take(cap).read_to_end(&mut buf); buf })
    });
    if let Some(mut stdin) = child.stdin.take() { let _ = stdin.write_all(&req); }
    let status = match wait_with_deadline(&mut child, max_ticks, max_bytes) {
        Ok(s) => s,
        Err(msg) => {
            if let Some(h) = out_reader { let _ = h.join(); }
            plugin_sandbox::set_last_trap(msg);
            return 0;
        }
    };
    let stdout = out_reader.and_then(|h| h.join().ok()).unwrap_or_default();
    decode_worker_reply(status, &stdout)
}
