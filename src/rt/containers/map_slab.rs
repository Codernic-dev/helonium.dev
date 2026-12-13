// SPDX-License-Identifier: Apache-2.0

use std::collections::HashMap;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::Mutex;

#[derive(Clone, PartialEq, Eq, Hash, Debug)]
pub enum MapKey {
    I64(i64),
    Bool(bool),
    Str(String),
    Bytes(Vec<u8>),
}

struct MultiSlotMap {
    entries: HashMap<MapKey, Vec<u64>>,
    keys_order: Vec<MapKey>,
}

static NEXT_MAP_ID: AtomicU64 = AtomicU64::new(1);
static MAP_SLAB: Mutex<Option<HashMap<u64, MultiSlotMap>>> = Mutex::new(None);

fn with_slab<F, R>(f: F) -> Option<R>
where
    F: FnOnce(&mut HashMap<u64, MultiSlotMap>) -> R,
{
    match MAP_SLAB.lock() {
        Ok(mut guard) => {
            let slab = guard.get_or_insert_with(HashMap::new);
            Some(f(slab))
        }
        Err(poisoned) => {
            let mut guard = poisoned.into_inner();
            let slab = guard.get_or_insert_with(HashMap::new);
            Some(f(slab))
        }
    }
}

pub fn map_new() -> u64 {
    let id = NEXT_MAP_ID.fetch_add(1, Ordering::Relaxed);
    with_slab(|slab| {
        slab.insert(
            id,
            MultiSlotMap {
                entries: HashMap::new(),
                keys_order: Vec::new(),
            },
        );
    });
    id
}

pub fn map_insert(handle: u64, key: MapKey, val: Vec<u64>) {
    with_slab(|slab| {
        if let Some(m) = slab.get_mut(&handle) {
            if !m.entries.contains_key(&key) {
                m.keys_order.push(key.clone());
            }
            m.entries.insert(key, val);
        }
    });
}

pub fn map_get(handle: u64, key: &MapKey) -> Option<Vec<u64>> {
    with_slab(|slab| slab.get(&handle).and_then(|m| m.entries.get(key).cloned())).flatten()
}

pub fn map_remove(handle: u64, key: &MapKey) -> Option<Vec<u64>> {
    with_slab(|slab| {
        if let Some(m) = slab.get_mut(&handle) {
            if let Some(removed) = m.entries.remove(key) {
                m.keys_order.retain(|k| k != key);
                return Some(removed);
            }
        }
        None
    })
    .flatten()
}

pub fn map_contains_key(handle: u64, key: &MapKey) -> bool {
    with_slab(|slab| {
        slab.get(&handle)
            .map(|m| m.entries.contains_key(key))
            .unwrap_or(false)
    })
    .unwrap_or(false)
}

pub fn map_len(handle: u64) -> usize {
    with_slab(|slab| slab.get(&handle).map(|m| m.entries.len()).unwrap_or(0)).unwrap_or(0)
}

pub fn map_keys(handle: u64) -> Vec<MapKey> {
    with_slab(|slab| {
        slab.get(&handle)
            .map(|m| m.keys_order.clone())
            .unwrap_or_default()
    })
    .unwrap_or_default()
}

pub fn map_free(handle: u64) {
    if handle == 0 { return; }
    with_slab(|slab| { slab.remove(&handle); });
}

pub fn reset_map_slab() {
    with_slab(|slab| { slab.clear(); slab.shrink_to(64); });
}
