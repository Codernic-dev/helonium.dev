// SPDX-License-Identifier: Apache-2.0

use std::collections::{HashMap, VecDeque};
use std::sync::{Mutex, OnceLock};

use crate::blake3::hash_hex;
use crate::rt::bytes_store::{alloc_bytes_buf, read_bytes_buf};
use crate::rt::json::{alloc_json, JsonVal};

struct KvPrefixCache {
    cap: usize,
    hits: u64,
    misses: u64,
    order: VecDeque<String>,
    entries: HashMap<String, Vec<u8>>,
}

static KV_POOLS: OnceLock<Mutex<Vec<KvPrefixCache>>> = OnceLock::new();

fn kv_pools() -> &'static Mutex<Vec<KvPrefixCache>> {
    KV_POOLS.get_or_init(|| Mutex::new(vec![KvPrefixCache {
        cap: 0,
        hits: 0,
        misses: 0,
        order: VecDeque::new(),
        entries: HashMap::new(),
    }]))
}

pub fn kv_prefix_new(cap_entries: i64) -> i64 {
    let cap = (cap_entries.max(1) as usize).min(4096);
    let cache = KvPrefixCache {
        cap,
        hits: 0,
        misses: 0,
        order: VecDeque::with_capacity(cap),
        entries: HashMap::with_capacity(cap),
    };
    let mut g = kv_pools().lock().unwrap_or_else(|e| e.into_inner());
    let id = g.len() as i64;
    g.push(cache);
    id
}

pub fn kv_prefix_put(pool_id: i64, prefix_key: &str, state_bytes_h: u64) -> String {
    let bytes = read_bytes_buf(state_bytes_h);
    let mut joined = Vec::with_capacity(prefix_key.len() + bytes.len());
    joined.extend_from_slice(prefix_key.as_bytes());
    joined.extend_from_slice(&bytes);
    let hex = hash_hex(&joined);
    let mut g = kv_pools().lock().unwrap_or_else(|e| e.into_inner());
    let Some(pool) = g.get_mut(pool_id as usize) else { return hex; };
    if pool.cap == 0 { return hex; }
    if !pool.entries.contains_key(prefix_key) {
        if pool.entries.len() >= pool.cap {
            if let Some(old) = pool.order.pop_front() {
                pool.entries.remove(&old);
            }
        }
        pool.order.push_back(prefix_key.to_string());
    }
    pool.entries.insert(prefix_key.to_string(), bytes);
    hex
}

pub fn kv_prefix_get(pool_id: i64, prefix_key: &str) -> u64 {
    let mut g = kv_pools().lock().unwrap_or_else(|e| e.into_inner());
    let Some(pool) = g.get_mut(pool_id as usize) else { return alloc_bytes_buf(Vec::new()); };
    if let Some(v) = pool.entries.get(prefix_key).cloned() {
        pool.hits += 1;
        return alloc_bytes_buf(v);
    }
    pool.misses += 1;
    alloc_bytes_buf(Vec::new())
}

pub fn kv_prefix_stats(pool_id: i64) -> u64 {
    let g = kv_pools().lock().unwrap_or_else(|e| e.into_inner());
    let (hits, misses, entries) = match g.get(pool_id as usize) {
        Some(p) => (p.hits, p.misses, p.entries.len() as i64),
        None => (0, 0, 0),
    };
    let total = hits + misses;
    let hit_rate = if total > 0 { (hits as f64) / (total as f64) } else { 0.0 };
    let obj = vec![
        ("hits".to_string(), JsonVal::Int(hits as i64)),
        ("misses".to_string(), JsonVal::Int(misses as i64)),
        ("entries".to_string(), JsonVal::Int(entries)),
        ("hit_rate".to_string(), JsonVal::Float(hit_rate)),
    ];
    alloc_json(JsonVal::Object(obj))
}
