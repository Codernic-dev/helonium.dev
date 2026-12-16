// SPDX-License-Identifier: Apache-2.0

use std::collections::VecDeque;
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::sync::{Condvar, Mutex, OnceLock};
use std::time::Duration;

#[derive(Debug, Clone, Copy)]
pub struct SystemBudget {
    pub cpu_cores: usize,
    pub total_mem_bytes: u64,
    pub max_worker_threads: usize,
    pub jit_rss_limit_bytes: u64,
}

impl SystemBudget {
    pub fn for_host() -> Self {
        let cpu_cores = std::thread::available_parallelism().map(|n| n.get()).unwrap_or(4).max(1);
        let total_mem_bytes = detect_total_memory_bytes();
        let mem_gb = (total_mem_bytes / (1024 * 1024 * 1024)).max(1) as usize;
        let auto_threads = cpu_cores.min((mem_gb / 2).max(1)).clamp(1, 64);
        let max_worker_threads = env_usize("HELO_MAX_THREADS").unwrap_or(auto_threads).clamp(1, 64);
        let default_jit = (total_mem_bytes / 4).clamp(512 * 1024 * 1024, 16 * 1024 * 1024 * 1024);
        let jit_rss_limit_bytes = env_usize("HELO_MAX_MEM_MB")
            .map(|mb| (mb as u64).saturating_mul(1024 * 1024))
            .unwrap_or(default_jit);
        Self { cpu_cores, total_mem_bytes, max_worker_threads, jit_rss_limit_bytes }
    }
}

fn env_usize(name: &str) -> Option<usize> {
    std::env::var(name).ok().and_then(|v| v.trim().parse::<usize>().ok()).filter(|&n| n > 0)
}

#[cfg(target_os = "macos")]
pub fn detect_total_memory_bytes() -> u64 {
    extern "C" {
        fn sysctlbyname(name: usize, oldp: &mut u64, oldlenp: &mut usize, newp: usize, newlen: usize) -> i32;
    }
    let mut mem: u64 = 0;
    let mut len = std::mem::size_of::<u64>();
    let rc = unsafe { sysctlbyname(b"hw.memsize\0".as_ptr() as usize, &mut mem, &mut len, 0, 0) };
    if rc == 0 && mem > 0 { mem } else { 8 * 1024 * 1024 * 1024 }
}

#[cfg(target_os = "linux")]
pub fn detect_total_memory_bytes() -> u64 {
    if let Ok(text) = std::fs::read_to_string("/proc/meminfo") {
        for line in text.lines() {
            if let Some(rest) = line.strip_prefix("MemTotal:") {
                if let Some(kb) = rest.split_whitespace().next().and_then(|s| s.parse::<u64>().ok()) {
                    return kb.saturating_mul(1024);
                }
            }
        }
    }
    8 * 1024 * 1024 * 1024
}

#[cfg(target_os = "windows")]
pub fn detect_total_memory_bytes() -> u64 {
    #[repr(C)]
    struct MemoryStatusEx { dw_length: u32, _load: u32, ull_total_phys: u64, _rest: [u64; 6] }
    extern "system" { fn GlobalMemoryStatusEx(buf: &mut MemoryStatusEx) -> i32; }
    let mut ms = MemoryStatusEx { dw_length: std::mem::size_of::<MemoryStatusEx>() as u32, _load: 0, ull_total_phys: 0, _rest: [0; 6] };
    if unsafe { GlobalMemoryStatusEx(&mut ms) } != 0 && ms.ull_total_phys > 0 { ms.ull_total_phys } else { 8 * 1024 * 1024 * 1024 }
}

#[cfg(not(any(target_os = "macos", target_os = "linux", target_os = "windows")))]
pub fn detect_total_memory_bytes() -> u64 { 8 * 1024 * 1024 * 1024 }

#[cfg(target_os = "macos")]
pub fn read_process_rss_bytes() -> u64 {
    extern "C" {
        fn mach_task_self() -> u32;
        fn task_info(target_task: u32, flavor: i32, out: usize, count: &mut u32) -> i32;
    }
    // TASK_VM_INFO (22, 93 ints): phys_footprint at byte offset 144 (slot 18) ignores MADV_FREE pages.
    let (mut vm_info, mut vm_count) = ([0u64; 47], 93u32);
    let (mut basic, mut b_count) = ([0u64; 10], 10u32);
    unsafe {
        let task = mach_task_self();
        if task_info(task, 22, vm_info.as_mut_ptr() as usize, &mut vm_count) == 0 && vm_info[18] > 0 {
            return vm_info[18];
        }
        if task_info(task, 20, basic.as_mut_ptr() as usize, &mut b_count) == 0 { basic[1] } else { 0 }
    }
}

#[cfg(target_os = "linux")]
pub fn read_process_rss_bytes() -> u64 {
    if let Ok(s) = std::fs::read_to_string("/proc/self/statm") {
        if let Some(pages) = s.split_whitespace().nth(1).and_then(|p| p.parse::<u64>().ok()) {
            let page_sz = crate::codegen::jit::pages::host_page_size() as u64;
            return pages.saturating_mul(page_sz);
        }
    }
    0
}

#[cfg(target_os = "windows")]
pub fn read_process_rss_bytes() -> u64 {
    #[repr(C)]
    struct ProcessMemoryCounters { cb: u32, _pf: u32, _peak: usize, working_set: usize, _rest: [usize; 6] }
    extern "system" { fn GetCurrentProcess() -> isize; fn K32GetProcessMemoryInfo(p: isize, out: &mut ProcessMemoryCounters, cb: u32) -> i32; }
    let cb = std::mem::size_of::<ProcessMemoryCounters>() as u32;
    let mut pmc = ProcessMemoryCounters { cb, _pf: 0, _peak: 0, working_set: 0, _rest: [0; 6] };
    if unsafe { K32GetProcessMemoryInfo(GetCurrentProcess(), &mut pmc, cb) } != 0 { pmc.working_set as u64 } else { 0 }
}

#[cfg(not(any(target_os = "macos", target_os = "linux", target_os = "windows")))]
pub fn read_process_rss_bytes() -> u64 { 0 }

pub fn run_bounded_queue<T: Send, R: Send, F: Fn(T) -> R + Sync>(
    items: Vec<T>,
    requested_workers: usize,
    work_fn: F,
) -> Vec<R> {
    let total = items.len();
    if total == 0 { return Vec::new(); }
    let budget = SystemBudget::for_host();
    let workers = requested_workers.max(1).min(budget.max_worker_threads).min(total);
    if workers == 1 {
        return items.into_iter().map(work_fn).collect();
    }
    let queue: Mutex<VecDeque<(usize, T)>> = Mutex::new(items.into_iter().enumerate().collect());
    let results: Mutex<Vec<Option<R>>> = Mutex::new((0..total).map(|_| None).collect());
    let f_ref = &work_fn;
    std::thread::scope(|scope| {
        for _ in 0..workers {
            scope.spawn(|| loop {
                let next = queue.lock().unwrap_or_else(|e| e.into_inner()).pop_front();
                let Some((idx, item)) = next else { break };
                let out = f_ref(item);
                let mut g = results.lock().unwrap_or_else(|e| e.into_inner());
                g[idx] = Some(out);
            });
        }
    });
    results.into_inner().unwrap_or_else(|e| e.into_inner()).into_iter().flatten().collect()
}

static WATCHDOG_USERS: AtomicUsize = AtomicUsize::new(0);
static WATCHDOG_STOP: AtomicBool = AtomicBool::new(false);
static RSS_READ_WARNED: AtomicBool = AtomicBool::new(false);
static WATCHDOG_GATE: OnceLock<(Mutex<()>, Condvar)> = OnceLock::new();
static WATCHDOG_THREAD: OnceLock<()> = OnceLock::new();

fn watchdog_loop() {
    let limit = SystemBudget::for_host().jit_rss_limit_bytes;
    let (mtx, cv) = WATCHDOG_GATE.get_or_init(|| (Mutex::new(()), Condvar::new()));
    let mut guard = mtx.lock().unwrap_or_else(|e| e.into_inner());
    while !WATCHDOG_STOP.load(Ordering::Acquire) {
        if WATCHDOG_USERS.load(Ordering::Acquire) == 0 {
            guard = cv.wait(guard).unwrap_or_else(|e| e.into_inner());
            continue;
        }
        let rss = read_process_rss_bytes();
        if rss == 0 && !RSS_READ_WARNED.swap(true, Ordering::AcqRel) {
            eprintln!("warning: MemoryWatchdog host RSS probe returned 0; process-wide memory limit degraded");
        }
        if limit > 0 && rss > limit {
            eprintln!(
                "error[E0603]: Helonium memory budget exceeded ({} MB > {} MB system limit); aborting to protect host OS",
                rss / (1024 * 1024),
                limit / (1024 * 1024),
            );
            std::process::exit(137);
        }
        let (next, _) = cv.wait_timeout(guard, Duration::from_millis(25)).unwrap_or_else(|e| e.into_inner());
        guard = next;
    }
}

pub struct MemoryWatchdog;

impl MemoryWatchdog {
    /// Starts a process-wide RSS watchdog thread (host last-resort guardrail, not per-worker OS isolation).
    pub fn start_for_host() -> Self {
        let gate = WATCHDOG_GATE.get_or_init(|| (Mutex::new(()), Condvar::new()));
        WATCHDOG_THREAD.get_or_init(|| {
            let _ = std::thread::Builder::new().name("helo-mem-guard".to_string()).spawn(watchdog_loop);
        });
        if WATCHDOG_USERS.fetch_add(1, Ordering::AcqRel) == 0 {
            gate.1.notify_one();
        }
        Self
    }
}

impl Drop for MemoryWatchdog {
    fn drop(&mut self) {
        WATCHDOG_USERS.fetch_sub(1, Ordering::AcqRel);
    }
}
