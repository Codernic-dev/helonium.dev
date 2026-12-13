// SPDX-License-Identifier: Apache-2.0

use std::sync::{Mutex, OnceLock};
use crate::rt::spin::SpinMutex;

static STR_ARENA: OnceLock<Mutex<Vec<Box<[u8]>>>> = OnceLock::new();

pub fn alloc_rt_str(s: impl Into<String>) -> (u64, u64) {
    let s = s.into();
    if s.is_empty() || !crate::rt::plugin_sandbox::charge_memory(s.len()) {
        static EMPTY: [u8; 1] = [0];
        return (EMPTY.as_ptr() as usize as u64, 0);
    }
    let boxed: Box<[u8]> = s.into_boxed_str().into_boxed_bytes();
    let ptr = boxed.as_ptr() as usize as u64;
    let len = boxed.len() as u64;
    let arena = STR_ARENA.get_or_init(|| Mutex::new(Vec::with_capacity(256)));
    arena.lock().unwrap_or_else(|e| e.into_inner()).push(boxed);
    (ptr, len)
}

#[derive(Clone, Default)]
pub enum VecStore {
    #[default]
    Empty,
    Scalars(Vec<i64>),
    Strings(Vec<(u64, u64)>),
}

static VEC_TABLE: OnceLock<SpinMutex<Vec<VecStore>>> = OnceLock::new();
static VEC_FREE: OnceLock<SpinMutex<Vec<usize>>> = OnceLock::new();

pub fn vecs() -> &'static SpinMutex<Vec<VecStore>> {
    VEC_TABLE.get_or_init(|| {
        let mut v = Vec::with_capacity(64);
        v.push(VecStore::Empty);
        SpinMutex::new(v)
    })
}

fn free_vec_list() -> &'static SpinMutex<Vec<usize>> {
    VEC_FREE.get_or_init(|| SpinMutex::new(Vec::new()))
}

fn alloc_vec_slot(item: VecStore) -> u64 {
    let mut g = vecs().lock();
    let mut f = free_vec_list().lock();
    while let Some(idx) = f.pop() {
        if idx > 0 && idx < g.len() && matches!(g[idx], VecStore::Empty) {
            g[idx] = item;
            return idx as u64;
        }
    }
    let id = g.len() as u64;
    g.push(item);
    id
}

pub fn free_vec_slot(handle: u64) {
    if handle == 0 { return; }
    let mut g = vecs().lock();
    let idx = handle as usize;
    if let Some(slot) = g.get_mut(idx) {
        if !matches!(slot, VecStore::Empty) {
            *slot = VecStore::Empty;
            free_vec_list().lock().push(idx);
        }
    }
}

pub fn create_str_vec(items: Vec<String>) -> u64 {
    if !crate::rt::plugin_sandbox::charge_memory(items.len().saturating_mul(16)) { return 0; }
    let pairs: Vec<(u64, u64)> = items.into_iter().map(alloc_rt_str).collect();
    alloc_vec_slot(VecStore::Strings(pairs))
}

pub fn create_scalar_vec(items: Vec<i64>) -> u64 {
    if !crate::rt::plugin_sandbox::charge_memory(items.len().saturating_mul(8)) { return 0; }
    alloc_vec_slot(VecStore::Scalars(items))
}

pub fn read_scalar_vec(handle: u64) -> Vec<i64> {
    let g = vecs().lock();
    match g.get(handle as usize) {
        Some(VecStore::Scalars(v)) => v.clone(),
        _ => Vec::new(),
    }
}

pub fn reset_str_and_vec_arenas() {
    if let Some(arena) = STR_ARENA.get() {
        let mut g = arena.lock().unwrap_or_else(|e| e.into_inner());
        g.clear();
        g.shrink_to(256);
    }
    if let Some(tbl) = VEC_TABLE.get() {
        let mut g = tbl.lock();
        if let Some(fl) = VEC_FREE.get() {
            fl.lock().clear();
        }
        g.clear();
        g.push(VecStore::Empty);
        g.shrink_to(64);
    }
}

static OVERRIDE_ARGS: OnceLock<Mutex<Option<Vec<String>>>> = OnceLock::new();

pub fn set_program_args(args: Vec<String>) {
    let lock = OVERRIDE_ARGS.get_or_init(|| Mutex::new(None));
    *lock.lock().unwrap_or_else(|e| e.into_inner()) = Some(args);
}

pub fn get_program_args() -> Vec<String> {
    if let Some(lock) = OVERRIDE_ARGS.get() {
        if let Some(v) = lock.lock().unwrap_or_else(|e| e.into_inner()).clone() {
            return v;
        }
    }
    std::env::args().collect()
}

static STR_TABLE: OnceLock<Mutex<Vec<String>>> = OnceLock::new();

pub fn alloc_str(s: impl Into<String>) -> u64 {
    let s = s.into();
    let lock = STR_TABLE.get_or_init(|| Mutex::new(vec![String::new()]));
    let mut g = lock.lock().unwrap_or_else(|e| e.into_inner());
    let id = g.len() as u64;
    g.push(s);
    id
}

pub fn read_str(h: u64) -> String {
    if h == 0 {
        return String::new();
    }
    if let Some(lock) = STR_TABLE.get() {
        let g = lock.lock().unwrap_or_else(|e| e.into_inner());
        if let Some(s) = g.get(h as usize) {
            return s.clone();
        }
    }
    if let Some(arena) = STR_ARENA.get() {
        let g = arena.lock().unwrap_or_else(|e| e.into_inner());
        for b in g.iter() {
            if b.as_ptr() as usize as u64 == h {
                return String::from_utf8_lossy(b).into_owned();
            }
        }
    }
    String::new()
}

