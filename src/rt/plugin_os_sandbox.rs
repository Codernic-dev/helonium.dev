// SPDX-License-Identifier: Apache-2.0

use std::io::{Read, Write};
use std::path::PathBuf;
use std::process::{Command, Stdio};

use crate::codegen::jit::MappedJitModule;
use crate::rt::bytes_store::{alloc_bytes_buf, read_bytes_buf};
use crate::rt::plugin_rt::get_plugin_blob;
use crate::rt::plugin_sandbox::{self, SandboxGuard};

#[cfg(unix)]
fn apply_rlimits(max_ticks: i64, _max_bytes: i64) {
    #[repr(C)]
    struct RLimit { rlim_cur: u64, rlim_max: u64 }
    extern "C" { fn setrlimit(resource: i32, rlp: *const RLimit) -> i32; }
    #[cfg(target_os = "macos")]
    const RLIMIT_CPU: i32 = 7;
    #[cfg(not(target_os = "macos"))]
    const RLIMIT_CPU: i32 = 0;
    #[cfg(target_os = "macos")]
    const RLIMIT_NOFILE: i32 = 8;
    #[cfg(not(target_os = "macos"))]
    const RLIMIT_NOFILE: i32 = 7;
    let cpu_secs = ((max_ticks.max(1) / 500_000).clamp(2, 30)) as u64;
    let cpu = RLimit { rlim_cur: cpu_secs, rlim_max: cpu_secs };
    let nofile = RLimit { rlim_cur: 8, rlim_max: 8 };
    unsafe { setrlimit(RLIMIT_CPU, &cpu); setrlimit(RLIMIT_NOFILE, &nofile); }
}

#[cfg(target_os = "macos")]
fn apply_kernel_sandbox(max_ticks: i64, max_bytes: i64) -> Result<(), String> {
    extern "C" {
        fn sandbox_init(profile: *const u8, flags: u64, errorbuf: *mut *mut u8) -> i32;
        fn sandbox_free_error(errorbuf: *mut u8);
    }
    const PROF: &[u8] = b"(version 1)\n(deny default)\n(allow process-info*)\n(allow sysctl-read)\n\0";
    let mut err: *mut u8 = std::ptr::null_mut();
    if unsafe { sandbox_init(PROF.as_ptr(), 0, &mut err) } != 0 {
        let msg = if err.is_null() { "sandbox_init failed".into() } else {
            let s = unsafe { std::ffi::CStr::from_ptr(err as *const _) }.to_string_lossy().into_owned();
            unsafe { sandbox_free_error(err); }
            s
        };
        return Err(msg);
    }
    apply_rlimits(max_ticks, max_bytes);
    Ok(())
}

#[cfg(target_os = "linux")]
fn apply_kernel_sandbox(max_ticks: i64, max_bytes: i64) -> Result<(), String> {
    #[repr(C)] struct SockFilter { code: u16, jt: u8, jf: u8, k: u32 }
    #[repr(C)] struct SockFprog { len: u16, filter: *const SockFilter }
    extern "C" { fn prctl(option: i32, a2: usize, a3: usize, a4: usize, a5: usize) -> i32; }
    apply_rlimits(max_ticks, max_bytes);
    #[cfg(target_arch = "x86_64")]
    const ALLOW: &[u32] = &[0, 1, 5, 9, 10, 11, 12, 15, 20, 28, 60, 131, 202, 228, 231, 318];
    #[cfg(target_arch = "aarch64")]
    const ALLOW: &[u32] = &[63, 64, 66, 80, 93, 94, 98, 113, 132, 139, 214, 215, 222, 226, 233, 278];
    #[cfg(not(any(target_arch = "x86_64", target_arch = "aarch64")))]
    const ALLOW: &[u32] = &[];
    let mut bpf = Vec::with_capacity(ALLOW.len() * 2 + 2);
    bpf.push(SockFilter { code: 0x20, jt: 0, jf: 0, k: 0 });
    for &nr in ALLOW {
        bpf.push(SockFilter { code: 0x15, jt: 0, jf: 1, k: nr });
        bpf.push(SockFilter { code: 0x06, jt: 0, jf: 0, k: 0x7fff_0000 });
    }
    bpf.push(SockFilter { code: 0x06, jt: 0, jf: 0, k: 0x8000_0000 });
    let prog = SockFprog { len: bpf.len() as u16, filter: bpf.as_ptr() };
    unsafe {
        if prctl(38, 1, 0, 0, 0) != 0 { return Err("prctl(NO_NEW_PRIVS) failed".into()); }
        if prctl(22, 2, &prog as *const _ as usize, 0, 0) != 0 { return Err("seccomp failed".into()); }
    }
    Ok(())
}

#[cfg(not(any(target_os = "macos", target_os = "linux")))]
fn apply_kernel_sandbox(_max_ticks: i64, _max_bytes: i64) -> Result<(), String> { Ok(()) }

fn write_worker_reply(ok: u8, payload: &[u8]) -> i32 {
    let mut out = Vec::with_capacity(5 + payload.len());
    out.push(ok);
    out.extend_from_slice(&(payload.len() as u32).to_le_bytes());
    out.extend_from_slice(payload);
    let mut stdout = std::io::stdout().lock();
    let _ = stdout.write_all(&out);
    let _ = stdout.flush();
    0
}

pub fn run_sandbox_worker_main() -> i32 {
    let mut raw = Vec::new();
    if std::io::stdin().read_to_end(&mut raw).is_err() || raw.len() < 32 {
        return write_worker_reply(0, b"SandboxError: invalid worker request");
    }
    let cap_mask = u32::from_le_bytes(raw[0..4].try_into().unwrap());
    let max_ticks = i64::from_le_bytes(raw[4..12].try_into().unwrap());
    let max_bytes = i64::from_le_bytes(raw[12..20].try_into().unwrap());
    let m_len = u32::from_le_bytes(raw[20..24].try_into().unwrap()) as usize;
    let in_len = u32::from_le_bytes(raw[24..28].try_into().unwrap()) as usize;
    let b_len = u32::from_le_bytes(raw[28..32].try_into().unwrap()) as usize;
    if raw.len() != 32 + m_len + in_len + b_len {
        return write_worker_reply(0, b"SandboxError: request size mismatch");
    }
    let method = String::from_utf8_lossy(&raw[32..32 + m_len]).into_owned();
    let input = raw[32 + m_len..32 + m_len + in_len].to_vec();
    let blob = &raw[32 + m_len + in_len..];
    if let Err(e) = apply_kernel_sandbox(max_ticks, max_bytes) {
        return write_worker_reply(0, e.as_bytes());
    }
    let in_h = alloc_bytes_buf(input);
    let guard = SandboxGuard::enter(cap_mask, max_ticks, max_bytes.max(0) as usize, method, 0, 0, in_h);
    match MappedJitModule::map_blob(blob) {
        Ok(m) => { let _ = m.execute(); }
        Err(e) => { drop(guard); return write_worker_reply(0, e.as_bytes()); }
    }
    let out = guard.finish();
    if let Some(t) = out.trapped { return write_worker_reply(0, t.message().as_bytes()); }
    let ret = out.ret_bytes_handle.map(read_bytes_buf).unwrap_or_default();
    write_worker_reply(1, &ret)
}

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

pub fn call_plugin_isolated(handle: u64, method: &str, payload_h: u64, max_ticks: i64, max_bytes: i64) -> u64 {
    let Some((blob, cap_mask)) = get_plugin_blob(handle) else { return 0; };
    let Some(exe) = resolve_worker_exe() else {
        plugin_sandbox::set_last_trap("SandboxError: helo worker binary not found".into());
        return 0;
    };
    let req = encode_worker_req(cap_mask, max_ticks, max_bytes, method, &read_bytes_buf(payload_h), &blob);
    let Ok(mut child) = Command::new(exe).env("HELO_SANDBOX_WORKER", "1")
        .stdin(Stdio::piped()).stdout(Stdio::piped()).stderr(Stdio::piped()).spawn() else {
        plugin_sandbox::set_last_trap("SandboxError: failed to spawn isolated worker".into());
        return 0;
    };
    if let Some(mut stdin) = child.stdin.take() { let _ = stdin.write_all(&req); }
    let Ok(out) = child.wait_with_output() else {
        plugin_sandbox::set_last_trap("SandboxError: isolated worker wait failed".into());
        return 0;
    };
    if !out.status.success() || out.stdout.len() < 5 {
        plugin_sandbox::set_last_trap(format!("SandboxKilled: worker exited with {:?}", out.status));
        return 0;
    }
    let len = u32::from_le_bytes(out.stdout[1..5].try_into().unwrap()) as usize;
    let slice = out.stdout.get(5..5 + len).unwrap_or(&[]);
    if out.stdout[0] == 1 { alloc_bytes_buf(slice.to_vec()) } else {
        plugin_sandbox::set_last_trap(String::from_utf8_lossy(slice).into_owned());
        0
    }
}
