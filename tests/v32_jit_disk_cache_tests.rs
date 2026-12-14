// SPDX-License-Identifier: Apache-2.0

use std::fs;
use std::path::PathBuf;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Mutex, MutexGuard};
use std::time::Instant;

use helonium::coc::CAP_ALL;
use helonium::jit_disk_cache;
use helonium::{clear_jit_plugin_memory_cache, jit_compile_hl_plugin};

static ENV_LOCK: Mutex<()> = Mutex::new(());
static DIR_SEQ: AtomicU64 = AtomicU64::new(0);

struct ScopedCacheDir {
    dir: PathBuf,
    prev: Option<String>,
    _guard: MutexGuard<'static, ()>,
}

impl ScopedCacheDir {
    fn new(tag: &str) -> Self {
        let guard = ENV_LOCK.lock().unwrap_or_else(|e| e.into_inner());
        let seq = DIR_SEQ.fetch_add(1, Ordering::Relaxed);
        let dir = std::env::temp_dir().join(format!("helo_v32_cache_{tag}_{}_{seq}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(&dir).unwrap();
        let prev = std::env::var("HELO_JIT_CACHE_DIR").ok();
        std::env::set_var("HELO_JIT_CACHE_DIR", &dir);
        clear_jit_plugin_memory_cache();
        Self { dir, prev, _guard: guard }
    }
}

impl Drop for ScopedCacheDir {
    fn drop(&mut self) {
        clear_jit_plugin_memory_cache();
        match &self.prev {
            Some(v) => std::env::set_var("HELO_JIT_CACHE_DIR", v),
            None => std::env::remove_var("HELO_JIT_CACHE_DIR"),
        }
        let _ = fs::remove_dir_all(&self.dir);
    }
}

fn sample_plugin_src() -> &'static str {
    r#"
#[capabilities(pure)]
fn fib_iter(n: i64) -> i64 {
    let mut a: i64 = 0;
    let mut b: i64 = 1;
    let mut i: i64 = 0;
    while i < n {
        let next = a + b;
        a = b;
        b = next;
        i = i + 1;
    }
    a
}

#[capabilities(pure)]
fn main() -> i64 {
    fib_iter(12) + fib_iter(10) - 100
}
"#
}

#[test]
fn cold_vs_warm_disk_vs_warm_mem_latency() {
    let scoped = ScopedCacheDir::new("latency");
    let src = sample_plugin_src();
    let abi = [0u8; 32];

    let t_cold = Instant::now();
    let cold = jit_compile_hl_plugin(src, &abi, CAP_ALL).expect("cold compile");
    let cold_us = t_cold.elapsed().as_micros();

    let direct_disk = jit_disk_cache::get(src.as_bytes(), CAP_ALL).expect("disk hit");
    assert_eq!(direct_disk, cold);

    clear_jit_plugin_memory_cache();
    let t_disk = Instant::now();
    let warm_disk = jit_compile_hl_plugin(src, &abi, CAP_ALL).expect("warm disk hit");
    let warm_disk_us = t_disk.elapsed().as_micros();
    assert_eq!(warm_disk, cold);

    let t_mem = Instant::now();
    let warm_mem = jit_compile_hl_plugin(src, &abi, CAP_ALL).expect("warm mem hit");
    let warm_mem_us = t_mem.elapsed().as_micros();
    assert_eq!(warm_mem, cold);

    println!(
        "JIT_DISK_CACHE_LATENCY cold_us={} warm_disk_us={} warm_mem_us={} blob_bytes={}",
        cold_us, warm_disk_us, warm_mem_us, cold.1.len()
    );
    assert!(warm_disk_us < cold_us, "warm_disk_us={warm_disk_us} >= cold_us={cold_us}");
    assert!(scoped.dir.exists());
}

#[test]
fn corrupted_disk_entry_fails_closed_and_recompiles() {
    let scoped = ScopedCacheDir::new("corrupt");
    let src = sample_plugin_src();
    let abi = [0u8; 32];
    let baseline = jit_compile_hl_plugin(src, &abi, CAP_ALL).expect("initial compile");
    let key = jit_disk_cache::cache_key(src.as_bytes(), CAP_ALL);
    let entry_file = jit_disk_cache::entry_path(&scoped.dir, &key);
    assert!(entry_file.is_file());

    let mut raw = fs::read(&entry_file).unwrap();
    let idx = raw.len() - 1;
    raw[idx] ^= 0x5a;
    fs::write(&entry_file, &raw).unwrap();

    clear_jit_plugin_memory_cache();
    assert!(jit_disk_cache::get(src.as_bytes(), CAP_ALL).is_none());
    assert!(!entry_file.exists());

    let recompiled = jit_compile_hl_plugin(src, &abi, CAP_ALL).expect("recompile after payload corrupt");
    assert_eq!(recompiled, baseline);
    assert!(entry_file.is_file());

    fs::write(&entry_file, b"BADMAGIC").unwrap();
    clear_jit_plugin_memory_cache();
    let repaired = jit_compile_hl_plugin(src, &abi, CAP_ALL).expect("recompile after magic corrupt");
    assert_eq!(repaired, baseline);
    assert_eq!(jit_disk_cache::get(src.as_bytes(), CAP_ALL), Some(baseline));
}

#[test]
fn concurrent_disk_cache_access_is_safe() {
    let scoped = ScopedCacheDir::new("concurrent");
    let payload: Vec<u8> = (0u8..=255).cycle().take(1024).collect();
    let handles: Vec<_> = (0..8)
        .map(|tid| {
            let dir = scoped.dir.clone();
            let data = payload.clone();
            std::thread::spawn(move || {
                for iter in 0..16u32 {
                    let src = format!("fn worker_{}() -> i64 {{ {} }}", tid % 3, iter % 2);
                    jit_disk_cache::put_in_dir(&dir, src.as_bytes(), CAP_ALL, CAP_ALL, &data).unwrap();
                    if let Some((caps, got)) = jit_disk_cache::get_in_dir(&dir, src.as_bytes(), CAP_ALL) {
                        assert_eq!(caps, CAP_ALL);
                        assert_eq!(got, data);
                    }
                }
            })
        })
        .collect();
    for h in handles {
        h.join().unwrap();
    }
    let leftover_tmp = fs::read_dir(&scoped.dir).unwrap().flatten()
        .filter(|e| e.file_name().to_string_lossy().ends_with(".part"))
        .count();
    assert_eq!(leftover_tmp, 0);
}
