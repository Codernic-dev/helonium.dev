// SPDX-License-Identifier: Apache-2.0

use std::io::{Read, Write};

use crate::codegen::jit::MappedJitModule;
use crate::rt::bytes_store::{alloc_bytes_buf, read_bytes_buf};
use crate::rt::plugin_sandbox::SandboxGuard;

pub use crate::rt::plugin_os_worker::call_plugin_isolated;

#[cfg(unix)]
fn apply_rlimits(max_ticks: i64, max_bytes: i64) -> Result<(), String> {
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
    const RLIMIT_CORE: i32 = 4;
    let cpu_secs = ((max_ticks.max(1) / 500_000).clamp(2, 30)) as u64;
    let cpu = RLimit { rlim_cur: cpu_secs, rlim_max: cpu_secs };
    let nofile = RLimit { rlim_cur: 8, rlim_max: 8 };
    let core = RLimit { rlim_cur: 0, rlim_max: 0 };
    let ok_base = unsafe {
        setrlimit(RLIMIT_CPU, &cpu) == 0
            && setrlimit(RLIMIT_NOFILE, &nofile) == 0
            && setrlimit(RLIMIT_CORE, &core) == 0
    };
    if !ok_base { return Err("SandboxError: setrlimit failed".into()); }
    #[cfg(target_os = "linux")]
    {
        const RLIMIT_AS: i32 = 9;
        let mem = (384u64 * 1024 * 1024).saturating_add((max_bytes.max(0) as u64).clamp(16 * 1024 * 1024, 512 * 1024 * 1024));
        let as_lim = RLimit { rlim_cur: mem, rlim_max: mem };
        if unsafe { setrlimit(RLIMIT_AS, &as_lim) } != 0 {
            return Err("SandboxError: setrlimit(RLIMIT_AS) failed".into());
        }
    }
    #[cfg(not(target_os = "linux"))]
    let _ = max_bytes;
    Ok(())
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
    apply_rlimits(max_ticks, max_bytes)?;
    Ok(())
}

#[cfg(target_os = "linux")]
fn apply_kernel_sandbox(max_ticks: i64, max_bytes: i64) -> Result<(), String> {
    #[repr(C)] struct SockFilter { code: u16, jt: u8, jf: u8, k: u32 }
    #[repr(C)] struct SockFprog { len: u16, filter: *const SockFilter }
    extern "C" { fn prctl(option: i32, a2: usize, a3: usize, a4: usize, a5: usize) -> i32; }
    apply_rlimits(max_ticks, max_bytes)?;
    #[cfg(target_arch = "x86_64")]
    const ARCH: (u32, u32, &[u32]) = (0xc000_003e, 9, &[0, 1, 5, 11, 12, 15, 20, 28, 60, 131, 202, 228, 231, 318]);
    #[cfg(target_arch = "aarch64")]
    const ARCH: (u32, u32, &[u32]) = (0xc000_00b7, 222, &[63, 64, 66, 80, 93, 94, 98, 113, 132, 139, 214, 215, 233, 278]);
    #[cfg(not(any(target_arch = "x86_64", target_arch = "aarch64")))]
    const ARCH: (u32, u32, &[u32]) = (0, u32::MAX, &[]);
    let mut bpf = Vec::with_capacity(ARCH.2.len() * 2 + 12);
    if ARCH.0 != 0 {
        bpf.push(SockFilter { code: 0x20, jt: 0, jf: 0, k: 4 });
        bpf.push(SockFilter { code: 0x15, jt: 1, jf: 0, k: ARCH.0 });
        bpf.push(SockFilter { code: 0x06, jt: 0, jf: 0, k: 0x8000_0000 });
        bpf.push(SockFilter { code: 0x20, jt: 0, jf: 0, k: 0 });
        bpf.push(SockFilter { code: 0x15, jt: 0, jf: 5, k: ARCH.1 });
        bpf.push(SockFilter { code: 0x20, jt: 0, jf: 0, k: 32 });
        bpf.push(SockFilter { code: 0x54, jt: 0, jf: 0, k: 0x4 });
        bpf.push(SockFilter { code: 0x15, jt: 0, jf: 1, k: 0 });
        bpf.push(SockFilter { code: 0x06, jt: 0, jf: 0, k: 0x7fff_0000 });
        bpf.push(SockFilter { code: 0x06, jt: 0, jf: 0, k: 0x8000_0000 });
    }
    bpf.push(SockFilter { code: 0x20, jt: 0, jf: 0, k: 0 });
    for &nr in ARCH.2 {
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

type WorkerRequest = (u32, i64, i64, String, Vec<u8>, Vec<u8>);

fn read_bounded_worker_request() -> Result<WorkerRequest, &'static [u8]> {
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
    let method = String::from_utf8_lossy(&body[..m_len]).into_owned();
    let input = body[m_len..m_len + in_len].to_vec();
    let blob = body[m_len + in_len..].to_vec();
    Ok((cap_mask, max_ticks, max_bytes, method, input, blob))
}

pub fn run_sandbox_worker_main() -> i32 {
    let (cap_mask, max_ticks, max_bytes, method, input, blob) = match read_bounded_worker_request() {
        Ok(req) => req,
        Err(msg) => return write_worker_reply(0, msg),
    };
    let mapped = match MappedJitModule::map_verified_blob(&blob) {
        Ok(m) => m,
        Err(e) => return write_worker_reply(0, e.as_bytes()),
    };
    if let Err(e) = apply_kernel_sandbox(max_ticks, max_bytes) {
        return write_worker_reply(0, e.as_bytes());
    }
    let in_h = alloc_bytes_buf(input);
    let guard = SandboxGuard::enter(cap_mask, max_ticks, max_bytes.max(0) as usize, method, 0, 0, in_h);
    let _ = mapped.execute();
    let out = guard.finish();
    if let Some(t) = out.trapped { return write_worker_reply(0, t.message().as_bytes()); }
    let ret = out.ret_bytes_handle.map(read_bytes_buf).unwrap_or_default();
    write_worker_reply(1, &ret)
}
