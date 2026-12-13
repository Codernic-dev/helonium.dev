// SPDX-License-Identifier: Apache-2.0

use std::collections::HashSet;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::Mutex;
use super::map_slab::MapKey;

struct MultiSlotSet {
    entries: HashSet<MapKey>,
}

static NEXT_SET_ID: AtomicU64 = AtomicU64::new(1);
static SET_SLAB: Mutex<Option<std::collections::HashMap<u64, MultiSlotSet>>> = Mutex::new(None);

fn with_slab<F, R>(f: F) -> Option<R>
where
    F: FnOnce(&mut std::collections::HashMap<u64, MultiSlotSet>) -> R,
{
    match SET_SLAB.lock() {
        Ok(mut guard) => {
            let slab = guard.get_or_insert_with(std::collections::HashMap::new);
            Some(f(slab))
        }
        Err(poisoned) => {
            let mut guard = poisoned.into_inner();
            let slab = guard.get_or_insert_with(std::collections::HashMap::new);
            Some(f(slab))
        }
    }
}

pub fn set_new() -> u64 {
    let id = NEXT_SET_ID.fetch_add(1, Ordering::Relaxed);
    with_slab(|slab| {
        slab.insert(id, MultiSlotSet { entries: HashSet::new() });
    });
    id
}

pub fn set_insert(handle: u64, key: MapKey) -> bool {
    with_slab(|slab| {
        slab.get_mut(&handle)
            .map(|s| s.entries.insert(key))
            .unwrap_or(false)
    })
    .unwrap_or(false)
}

pub fn set_contains(handle: u64, key: &MapKey) -> bool {
    with_slab(|slab| {
        slab.get(&handle)
            .map(|s| s.entries.contains(key))
            .unwrap_or(false)
    })
    .unwrap_or(false)
}

pub fn set_remove(handle: u64, key: &MapKey) -> bool {
    with_slab(|slab| {
        slab.get_mut(&handle)
            .map(|s| s.entries.remove(key))
            .unwrap_or(false)
    })
    .unwrap_or(false)
}

pub fn set_len(handle: u64) -> usize {
    with_slab(|slab| slab.get(&handle).map(|s| s.entries.len()).unwrap_or(0)).unwrap_or(0)
}

pub fn set_free(handle: u64) {
    if handle == 0 { return; }
    with_slab(|slab| { slab.remove(&handle); });
}

pub fn reset_set_slab() {
    with_slab(|slab| { slab.clear(); slab.shrink_to(64); });
}
