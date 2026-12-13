// SPDX-License-Identifier: Apache-2.0

use std::sync::{Arc, Mutex, OnceLock};

use crate::rt::ffi::read_arg;

use super::sync_slab::{invoke_with_ptr, rwlock_table, shared_table};

type SlotMutex = Arc<Mutex<Vec<u64>>>;
static MUTEX_SLOTS: OnceLock<Mutex<Vec<SlotMutex>>> = OnceLock::new();

fn mutex_table() -> &'static Mutex<Vec<SlotMutex>> {
    MUTEX_SLOTS.get_or_init(|| {
        let mut v = Vec::with_capacity(64);
        v.push(Arc::new(Mutex::new(Vec::new())));
        Mutex::new(v)
    })
}

pub fn shared_clone(id: u64) -> u64 {
    let mut g = shared_table().lock().unwrap_or_else(|e| e.into_inner());
    let Some(arc) = g.get(id as usize).cloned() else { return 0; };
    let new_id = g.len() as u64;
    g.push(arc);
    new_id
}

pub fn shared_strong_count(id: u64) -> u64 {
    let g = shared_table().lock().unwrap_or_else(|e| e.into_inner());
    g.get(id as usize).map_or(0, |a| Arc::strong_count(a) as u64)
}

pub fn rwlock_clone(id: u64) -> u64 {
    let mut g = rwlock_table().lock().unwrap_or_else(|e| e.into_inner());
    let Some(arc) = g.get(id as usize).cloned() else { return 0; };
    let new_id = g.len() as u64;
    g.push(arc);
    new_id
}

pub fn rwlock_try_read(id: u64) -> Option<Vec<u64>> {
    let entry = rwlock_table().lock().unwrap_or_else(|e| e.into_inner()).get(id as usize).cloned()?;
    entry.try_read().ok().map(|g| g.clone())
}

pub fn rwlock_try_write(id: u64, slots: Vec<u64>) -> bool {
    let Some(entry) = rwlock_table().lock().unwrap_or_else(|e| e.into_inner()).get(id as usize).cloned() else {
        return false;
    };
    let Ok(mut guard) = entry.try_write() else { return false; };
    *guard = slots;
    true
}

pub fn mutex_new(slots: Vec<u64>) -> u64 {
    let mut g = mutex_table().lock().unwrap_or_else(|e| e.into_inner());
    let id = g.len() as u64;
    g.push(Arc::new(Mutex::new(slots)));
    id
}

pub fn mutex_get(id: u64) -> Vec<u64> {
    let entry = mutex_table().lock().unwrap_or_else(|e| e.into_inner()).get(id as usize).cloned();
    entry.map(|a| a.lock().unwrap_or_else(|e| e.into_inner()).clone()).unwrap_or_default()
}

pub fn mutex_set(id: u64, slots: Vec<u64>) {
    if let Some(a) = mutex_table().lock().unwrap_or_else(|e| e.into_inner()).get(id as usize).cloned() {
        *a.lock().unwrap_or_else(|e| e.into_inner()) = slots;
    }
}

pub fn mutex_swap(id: u64, slots: Vec<u64>) -> Vec<u64> {
    let Some(a) = mutex_table().lock().unwrap_or_else(|e| e.into_inner()).get(id as usize).cloned() else {
        return Vec::new();
    };
    let mut guard = a.lock().unwrap_or_else(|e| e.into_inner());
    std::mem::replace(&mut *guard, slots)
}

pub fn mutex_try_get(id: u64) -> Option<Vec<u64>> {
    let entry = mutex_table().lock().unwrap_or_else(|e| e.into_inner()).get(id as usize).cloned()?;
    entry.try_lock().ok().map(|g| g.clone())
}

pub fn mutex_clone(id: u64) -> u64 {
    let mut g = mutex_table().lock().unwrap_or_else(|e| e.into_inner());
    let Some(arc) = g.get(id as usize).cloned() else { return 0; };
    let new_id = g.len() as u64;
    g.push(arc);
    new_id
}

pub fn mutex_is_poisoned(id: u64) -> bool {
    mutex_table()
        .lock()
        .unwrap_or_else(|e| e.into_inner())
        .get(id as usize)
        .is_some_and(|a| a.is_poisoned())
}

pub fn mutex_fetch_add(id: u64, delta: i64) -> i64 {
    let Some(a) = mutex_table().lock().unwrap_or_else(|e| e.into_inner()).get(id as usize).cloned() else {
        return 0;
    };
    let mut guard = a.lock().unwrap_or_else(|e| e.into_inner());
    let prev = guard.first().copied().unwrap_or(0) as i64;
    if let Some(slot) = guard.first_mut() {
        *slot = prev.wrapping_add(delta) as u64;
    } else {
        guard.push(delta as u64);
    }
    prev
}

pub fn mutex_with(args_ptr: usize, rets_ptr: usize) -> u64 {
    let id = read_arg(args_ptr, 0) as usize;
    let tramp_addr = read_arg(args_ptr, 1) as usize;
    let fn_addr = read_arg(args_ptr, 2) as usize;
    let env_ptr = read_arg(args_ptr, 3);
    let is_agg_ret = read_arg(args_ptr, 4) != 0;
    let ret_slots = read_arg(args_ptr, 5) as usize;
    let Some(arc) = mutex_table().lock().unwrap_or_else(|e| e.into_inner()).get(id).cloned() else {
        return 0;
    };
    let mut guard = arc.lock().unwrap_or_else(|e| e.into_inner());
    let data_ptr = guard.as_mut_ptr() as usize as u64;
    invoke_with_ptr(tramp_addr, fn_addr, env_ptr, data_ptr, is_agg_ret, ret_slots, rets_ptr)
}
