// SPDX-License-Identifier: Apache-2.0

use std::io::{Read, Write};
use std::path::PathBuf;
use std::process::{Child, Command, ExitStatus, Stdio};
use std::time::{Duration, Instant};

use crate::codegen::{self, Target};
use crate::ir::IrModule;
use crate::rt;
use crate::span::{Diagnostic, Span};

fn resolve_unit_worker_exe() -> Option<PathBuf> {
    for var in ["HELO_UNIT_WORKER_BIN", "HELO_SANDBOX_WORKER_BIN"] {
        if let Some(p) = std::env::var_os(var).filter(|s| !s.is_empty()) {
            let pb = PathBuf::from(p);
            if pb.is_file() { return Some(pb); }
        }
    }
    let cur = std::env::current_exe().ok()?;
    if cur.file_stem().and_then(|s| s.to_str()) == Some("helo") { return Some(cur); }
    for dir in [cur.parent(), cur.parent().and_then(|p| p.parent())].into_iter().flatten() {
        for name in ["helo", "helo.exe"] {
            let cand = dir.join(name);
            if cand.is_file() { return Some(cand); }
        }
    }
    None
}

fn encode_unit_worker_req(program_name: &str, blob: &[u8]) -> Vec<u8> {
    let name_bytes = program_name.as_bytes();
    let mut req = Vec::with_capacity(8 + name_bytes.len() + blob.len());
    req.extend_from_slice(&(name_bytes.len() as u32).to_le_bytes());
    req.extend_from_slice(&(blob.len() as u32).to_le_bytes());
    req.extend_from_slice(name_bytes);
    req.extend_from_slice(blob);
    req
}

fn exit_code_from_status(status: ExitStatus) -> i32 {
    if status.success() { return 0; }
    if let Some(code) = status.code().filter(|&c| c != 0) { return code; }
    #[cfg(unix)]
    {
        use std::os::unix::process::ExitStatusExt;
        if let Some(sig) = status.signal() { return 128 + sig; }
    }
    1
}

fn wait_child_with_timeout(child: &mut Child, timeout: Duration) -> Result<i32, String> {
    let deadline = Instant::now() + timeout;
    let mut delay_us = 250u64;
    while Instant::now() < deadline {
        match child.try_wait() {
            Ok(Some(status)) => return Ok(exit_code_from_status(status)),
            Ok(None) => {
                std::thread::sleep(Duration::from_micros(delay_us));
                delay_us = (delay_us * 2).min(5_000);
            }
            Err(e) => return Err(format!("isolated unit worker wait failed: {e}")),
        }
    }
    if let Ok(Some(status)) = child.try_wait() {
        return Ok(exit_code_from_status(status));
    }
    let _ = child.kill();
    let _ = child.wait();
    Ok(124)
}

pub fn run_unit_ir_isolated(
    ir_mod: &IrModule,
    program_name: &str,
    timeout: Duration,
) -> Result<i32, Vec<Diagnostic>> {
    let blob = codegen::jit::emit_verified_hosted_blob_from_ir(ir_mod, Target::host())
        .map_err(|msg| vec![Diagnostic::error("E0601", Span::new(0, 0), msg)])?;
    let exe = resolve_unit_worker_exe().ok_or_else(|| {
        vec![Diagnostic::error("E0602", Span::new(0, 0), "isolated unit worker binary (`helo`) not found")]
    })?;
    let req = encode_unit_worker_req(program_name, blob.as_bytes());
    let mut child = Command::new(exe)
        .env("HELO_UNIT_WORKER", "1")
        .stdin(Stdio::piped())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .spawn()
        .map_err(|e| vec![Diagnostic::error("E0602", Span::new(0, 0), format!("failed to spawn unit worker: {e}"))])?;
    if let Some(mut stdin) = child.stdin.take() {
        let _ = stdin.write_all(&req);
    }
    wait_child_with_timeout(&mut child, timeout)
        .map_err(|msg| vec![Diagnostic::error("E0602", Span::new(0, 0), msg)])
}

pub fn run_unit_worker_main() -> i32 {
    let mut raw = Vec::new();
    if std::io::stdin().read_to_end(&mut raw).is_err() || raw.len() < 8 {
        return 102;
    }
    let name_len = u32::from_le_bytes([raw[0], raw[1], raw[2], raw[3]]) as usize;
    let blob_len = u32::from_le_bytes([raw[4], raw[5], raw[6], raw[7]]) as usize;
    if Some(raw.len()) != 8usize.checked_add(name_len).and_then(|v| v.checked_add(blob_len)) {
        return 102;
    }
    let program_name = String::from_utf8_lossy(&raw[8..8 + name_len]).into_owned();
    let blob = &raw[8 + name_len..];
    crate::ensure_jit_plugin_compiler();
    rt::set_program_args(vec![program_name]);
    rt::set_suppress_jit_stdout(true);
    let _watchdog = crate::sys_limits::MemoryWatchdog::start_for_host();
    let code = codegen::jit::MappedJitModule::map_verified_blob(blob)
        .map(|m| m.execute())
        .unwrap_or(102);
    rt::set_suppress_jit_stdout(false);
    code
}
