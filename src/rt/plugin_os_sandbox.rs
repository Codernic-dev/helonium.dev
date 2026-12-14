// SPDX-License-Identifier: Apache-2.0

use crate::codegen::jit::MappedJitModule;
use crate::rt::bytes_store::{alloc_bytes_buf, read_bytes_buf};
use crate::rt::plugin_os_ipc::{read_bounded_worker_request, write_worker_reply};
use crate::rt::plugin_sandbox::SandboxGuard;

pub use crate::rt::plugin_os_worker::call_plugin_isolated;

#[cfg(unix)]
fn apply_rlimits(max_ticks: i64, max_bytes: i64) -> Result<(), String> {
    #[repr(C)]
    struct RLimit { rlim_cur: u64, rlim_max: u64 }
    extern "C" { fn setrlimit(resource: i32, rlp: *const RLimit) -> i32; }
    #[cfg(target_os = "macos")]
    const RLIMIT_NOFILE: i32 = 8;
    #[cfg(not(target_os = "macos"))]
    const RLIMIT_NOFILE: i32 = 7;
    let cpu_secs = ((max_ticks.max(1) / 500_000).clamp(2, 30)) as u64;
    let cpu = RLimit { rlim_cur: cpu_secs, rlim_max: cpu_secs };
    let nofile = RLimit { rlim_cur: 8, rlim_max: 8 };
    let zero = RLimit { rlim_cur: 0, rlim_max: 0 };
    if unsafe { setrlimit(0, &cpu) != 0 || setrlimit(RLIMIT_NOFILE, &nofile) != 0 || setrlimit(4, &zero) != 0 } {
        return Err(format!("SandboxError: setrlimit failed: {}", std::io::Error::last_os_error()));
    }
    #[cfg(any(target_os = "macos", target_os = "linux"))]
    if unsafe { setrlimit(1, &zero) } != 0 {
        return Err(format!("SandboxError: setrlimit(RLIMIT_FSIZE) failed: {}", std::io::Error::last_os_error()));
    }
    #[cfg(target_os = "linux")]
    {
        let mem = (384u64 * 1024 * 1024).saturating_add((max_bytes.max(0) as u64).clamp(16 * 1024 * 1024, 512 * 1024 * 1024));
        if unsafe { setrlimit(9, &RLimit { rlim_cur: mem, rlim_max: mem }) } != 0 {
            return Err(format!("SandboxError: setrlimit(RLIMIT_AS) failed: {}", std::io::Error::last_os_error()));
        }
    }
    #[cfg(not(target_os = "linux"))]
    let _ = max_bytes;
    Ok(())
}

#[cfg(target_os = "macos")]
pub(crate) fn child_phys_footprint_bytes(pid: u32) -> Result<Option<u64>, i32> {
    extern "C" { fn proc_pid_rusage(pid: i32, flavor: i32, buffer: usize) -> i32; }
    let mut info = [0u64; 37];
    let rc = unsafe { proc_pid_rusage(pid as i32, 2, std::ptr::addr_of_mut!(info) as usize) };
    if rc == 0 { Ok(Some(info[9])) } else {
        Err(std::io::Error::last_os_error().raw_os_error().unwrap_or(-1))
    }
}

#[cfg(not(target_os = "macos"))]
pub(crate) fn child_phys_footprint_bytes(_pid: u32) -> Result<Option<u64>, i32> { Ok(None) }

#[cfg(target_os = "macos")]
fn apply_kernel_sandbox(max_ticks: i64, max_bytes: i64) -> Result<(), String> {
    extern "C" {
        fn sandbox_init(profile: *const u8, flags: u64, errorbuf: *mut *mut u8) -> i32;
        fn sandbox_free_error(errorbuf: *mut u8);
    }
    const PROF: &[u8] = b"(version 1)\n(deny default)\n(allow process-info*)\n(allow sysctl-read)\n\0";
    apply_rlimits(max_ticks, max_bytes)?;
    let mut err: *mut u8 = std::ptr::null_mut();
    if unsafe { sandbox_init(PROF.as_ptr(), 0, &mut err) } != 0 {
        let msg = if err.is_null() { "sandbox_init failed".into() } else {
            let s = unsafe { std::ffi::CStr::from_ptr(err as *const _) }.to_string_lossy().into_owned();
            unsafe { sandbox_free_error(err); }
            s
        };
        return Err(msg);
    }
    Ok(())
}

#[cfg(target_os = "linux")]
#[path = "plugin_os_sandbox_linux.rs"]
mod linux;

#[cfg(target_os = "linux")]
fn apply_kernel_sandbox(max_ticks: i64, max_bytes: i64) -> Result<(), String> {
    extern "C" {
        fn prctl(option: i32, a2: usize, a3: usize, a4: usize, a5: usize) -> i32;
        fn syscall(num: std::ffi::c_long, ...) -> std::ffi::c_long;
        fn close(fd: i32) -> i32;
    }
    apply_rlimits(max_ticks, max_bytes)?;
    let bpf = linux::build_seccomp_bpf();
    let len = u16::try_from(bpf.len()).map_err(|_| "seccomp filter overflow".to_string())?;
    let prog = linux::SockFprog { len, filter: bpf.as_ptr() as usize };
    unsafe {
        if prctl(4, 0, 0, 0, 0) != 0 { return Err("prctl(PR_SET_DUMPABLE) failed".into()); }
        if prctl(38, 1, 0, 0, 0) != 0 { return Err("prctl(NO_NEW_PRIVS) failed".into()); }
        let abi = syscall(linux::SYS_LANDLOCK_CREATE_RULESET, 0usize, 0usize, linux::LANDLOCK_CREATE_RULESET_VERSION);
        if abi >= 1 {
            let (attr, attr_sz) = linux::landlock_ruleset_attr_for_abi(abi);
            let fd = syscall(linux::SYS_LANDLOCK_CREATE_RULESET, std::ptr::addr_of!(attr) as usize, attr_sz, 0usize);
            if fd >= 0 {
                let rc = syscall(linux::SYS_LANDLOCK_RESTRICT_SELF, fd, 0usize);
                let err = std::io::Error::last_os_error();
                let _ = close(fd as i32);
                if rc != 0 { return Err(format!("SandboxError: landlock_restrict_self failed: {err}")); }
            } else if !linux::is_landlock_unsupported(std::io::Error::last_os_error().raw_os_error()) {
                return Err(format!("SandboxError: landlock_create_ruleset failed: {}", std::io::Error::last_os_error()));
            }
        } else if !linux::is_landlock_unsupported(std::io::Error::last_os_error().raw_os_error()) {
            return Err(format!("SandboxError: landlock_create_ruleset(version) failed: {}", std::io::Error::last_os_error()));
        }
        let _ = prctl(65, 1, 0, 0, 0);
        if prctl(22, 2, std::ptr::addr_of!(prog) as usize, 0, 0) != 0 { return Err("seccomp failed".into()); }
    }
    Ok(())
}

#[cfg(target_os = "windows")]
#[repr(C)]
struct WinJobBasic {
    per_proc_user_time: i64, per_job_user_time: i64, limit_flags: u32,
    min_ws: usize, max_ws: usize, active_proc_limit: u32,
    affinity: usize, prio: u32, sched: u32,
}

#[cfg(target_os = "windows")]
#[repr(C)]
struct WinJobExtended {
    basic: WinJobBasic, io_counters: [u64; 6],
    proc_mem: usize, job_mem: usize, peak_proc_mem: usize, peak_job_mem: usize,
}

#[cfg(target_os = "windows")]
fn apply_kernel_sandbox(max_ticks: i64, max_bytes: i64) -> Result<(), String> {
    extern "system" {
        fn CreateJobObjectW(attrs: usize, name: usize) -> isize;
        fn SetInformationJobObject(job: isize, class: u32, info: usize, len: u32) -> i32;
        fn AssignProcessToJobObject(job: isize, proc_h: isize) -> i32;
        fn GetCurrentProcess() -> isize;
        fn CloseHandle(h: isize) -> i32;
    }
    let cpu_secs = ((max_ticks.max(1) / 500_000).clamp(2, 30)) as i64;
    let mem = (384usize * 1024 * 1024).saturating_add((max_bytes.max(0) as usize).clamp(16 * 1024 * 1024, 512 * 1024 * 1024));
    let info = WinJobExtended {
        basic: WinJobBasic {
            per_proc_user_time: cpu_secs.saturating_mul(10_000_000), per_job_user_time: 0,
            limit_flags: 0x0000_0002 | 0x0000_0008 | 0x0000_0100 | 0x0000_2000,
            min_ws: 0, max_ws: 0, active_proc_limit: 1, affinity: 0, prio: 0, sched: 0,
        },
        io_counters: [0; 6], proc_mem: mem, job_mem: 0, peak_proc_mem: 0, peak_job_mem: 0,
    };
    let job = unsafe { CreateJobObjectW(0, 0) };
    if job == 0 { return Err("SandboxError: CreateJobObjectW failed".into()); }
    let sz = std::mem::size_of::<WinJobExtended>() as u32;
    if unsafe { SetInformationJobObject(job, 9, std::ptr::addr_of!(info) as usize, sz) } == 0 {
        unsafe { CloseHandle(job); }
        return Err("SandboxError: SetInformationJobObject failed".into());
    }
    if unsafe { AssignProcessToJobObject(job, GetCurrentProcess()) } == 0 {
        unsafe { CloseHandle(job); }
        return Err("SandboxError: AssignProcessToJobObject failed".into());
    }
    Ok(())
}

#[cfg(not(any(target_os = "macos", target_os = "linux", target_os = "windows")))]
fn apply_kernel_sandbox(_max_ticks: i64, _max_bytes: i64) -> Result<(), String> { Ok(()) }

pub fn run_sandbox_worker_main() -> i32 {
    let (cap_mask, max_ticks, max_bytes, m_len, in_len, body) = match read_bounded_worker_request() {
        Ok(req) => req,
        Err(msg) => return write_worker_reply(0, msg),
    };
    let method = String::from_utf8_lossy(&body[..m_len]).into_owned();
    let input = body[m_len..m_len + in_len].to_vec();
    let mapped = match MappedJitModule::map_verified_blob(&body[m_len + in_len..]) {
        Ok(m) => m,
        Err(e) => return write_worker_reply(0, e.as_bytes()),
    };
    if let Err(e) = apply_kernel_sandbox(max_ticks, max_bytes) { return write_worker_reply(0, e.as_bytes()); }
    let in_h = alloc_bytes_buf(input);
    let guard = SandboxGuard::enter(cap_mask, max_ticks, usize::try_from(max_bytes).unwrap_or(usize::MAX), method, 0, 0, in_h);
    let _ = mapped.execute();
    let out = guard.finish();
    if let Some(t) = out.trapped { return write_worker_reply(0, t.message().as_bytes()); }
    write_worker_reply(1, &out.ret_bytes_handle.map(read_bytes_buf).unwrap_or_default())
}
