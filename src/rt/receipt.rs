// SPDX-License-Identifier: Apache-2.0

use std::path::Path;
use std::sync::atomic::{AtomicBool, AtomicU32, AtomicU64, Ordering};
use std::sync::{Mutex, OnceLock};

static VAULT: OnceLock<Mutex<Vec<String>>> = OnceLock::new();

fn vault() -> &'static Mutex<Vec<String>> {
    VAULT.get_or_init(|| Mutex::new(vec![String::new()]))
}

pub fn seal_secret(raw: String) -> u64 {
    let mut g = vault().lock().unwrap_or_else(|e| e.into_inner());
    let handle = g.len() as u64;
    g.push(raw);
    handle
}

pub fn secret_from_env(var_name: &str) -> u64 {
    let val = std::env::var(var_name).unwrap_or_default();
    seal_secret(val)
}

pub fn expose_secret(handle: u64) -> String {
    let g = vault().lock().unwrap_or_else(|e| e.into_inner());
    let idx = handle as usize;
    if idx > 0 && idx < g.len() {
        g[idx].clone()
    } else {
        String::new()
    }
}

pub fn redacted_label(_handle: u64) -> &'static str {
    "[REDACTED_SECRET]"
}

#[derive(Default)]
struct ReceiptRecorder {
    loaded_plugin_hashes: Vec<String>,
}

static RECEIPT_ACTIVE: AtomicBool = AtomicBool::new(false);
static RT_OP_CALLS: AtomicU64 = AtomicU64::new(0);
static ACTIVE_SUBSYSTEMS_MASK: AtomicU32 = AtomicU32::new(0);
static RECORDER: OnceLock<Mutex<ReceiptRecorder>> = OnceLock::new();

fn recorder() -> &'static Mutex<ReceiptRecorder> {
    RECORDER.get_or_init(|| Mutex::new(ReceiptRecorder::default()))
}

pub fn record_rt_op(op: u32) {
    if !RECEIPT_ACTIVE.load(Ordering::Relaxed) {
        return;
    }
    RT_OP_CALLS.fetch_add(1, Ordering::Relaxed);
    let bit = match op {
        1..=19 => 1 << 0,
        20..=29 => 1 << 1,
        30..=39 => 1 << 2,
        40..=59 => 1 << 3,
        60..=79 => 1 << 4,
        80..=99 => 1 << 5,
        100..=119 => 1 << 6,
        120..=139 => 1 << 7,
        140..=149 => 1 << 8,
        150..=199 => 1 << 9,
        200..=269 => 1 << 10,
        270..=279 => 1 << 11,
        280..=399 => 1 << 12,
        _ => 0,
    };
    if bit != 0 {
        ACTIVE_SUBSYSTEMS_MASK.fetch_or(bit, Ordering::Relaxed);
    }
}

pub fn record_plugin_hash(hash_hex: String) {
    if !RECEIPT_ACTIVE.load(Ordering::Relaxed) {
        return;
    }
    let mut g = recorder().lock().unwrap_or_else(|e| e.into_inner());
    if !g.loaded_plugin_hashes.contains(&hash_hex) {
        g.loaded_plugin_hashes.push(hash_hex);
    }
}

pub fn reset_receipt_telemetry() {
    RECEIPT_ACTIVE.store(true, Ordering::Relaxed);
    RT_OP_CALLS.store(0, Ordering::Relaxed);
    ACTIVE_SUBSYSTEMS_MASK.store(0, Ordering::Relaxed);
    let mut g = recorder().lock().unwrap_or_else(|e| e.into_inner());
    g.loaded_plugin_hashes.clear();
}

fn build_plugins_json(hashes: &[String]) -> String {
    let mut s = String::from("[");
    for (i, h) in hashes.iter().enumerate() {
        if i > 0 {
            s.push(',');
        }
        s.push('"');
        s.push_str(h);
        s.push('"');
    }
    s.push(']');
    s
}

pub fn write_execution_receipt(
    path: &Path,
    project_name: &str,
    exit_code: i32,
    elapsed_ms: u64,
) -> Result<String, String> {
    let op_calls = RT_OP_CALLS.load(Ordering::Relaxed);
    let active_mask = ACTIVE_SUBSYSTEMS_MASK.load(Ordering::Relaxed);
    let hashes = {
        let g = recorder().lock().unwrap_or_else(|e| e.into_inner());
        g.loaded_plugin_hashes.clone()
    };
    let ockham_json = crate::rt::ockham::stats_json();
    let tar_hash = crate::rt::tar_replay::current_tar_hash();
    let plugins_json = build_plugins_json(&hashes);
    let escaped_name = crate::rt::json::escape_json_string(project_name);

    let canonical = format!(
        "{{\"active_subsystems_mask\":{},\"elapsed_ms\":{},\"exit_code\":{},\"loaded_plugin_hashes\":{},\"ockham\":{},\"project_name\":\"{}\",\"rt_op_calls\":{},\"tar_trace_hash\":\"{}\"}}",
        active_mask, elapsed_ms, exit_code, plugins_json, ockham_json, escaped_name, op_calls, tar_hash
    );
    let digest = crate::blake3::hash_hex(canonical.as_bytes());

    let payload = format!(
        "{{\n  \"project_name\": \"{}\",\n  \"exit_code\": {},\n  \"elapsed_ms\": {},\n  \"rt_op_calls\": {},\n  \"active_subsystems_mask\": {},\n  \"loaded_plugin_hashes\": {},\n  \"ockham\": {},\n  \"tar_trace_hash\": \"{}\",\n  \"blake3_receipt\": \"{}\"\n}}\n",
        escaped_name, exit_code, elapsed_ms, op_calls, active_mask, plugins_json, ockham_json, tar_hash, digest
    );

    if let Some(parent) = path.parent() {
        let _ = std::fs::create_dir_all(parent);
    }
    std::fs::write(path, payload).map_err(|e| e.to_string())?;
    Ok(digest)
}
