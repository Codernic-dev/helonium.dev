// SPDX-License-Identifier: Apache-2.0

#[path = "store_str.rs"]
mod store_str;
pub use store_str::{
    alloc_rt_boxed, alloc_rt_bytes, alloc_rt_str, alloc_str, get_program_args, read_str, set_program_args,
};

use std::cell::Cell;
use std::sync::OnceLock;
use crate::rt::spin::SpinMutex;

thread_local! {
    static CURRENT_JIT_EPOCH: Cell<u64> = const { Cell::new(0) };
}

pub fn set_jit_epoch(epoch: u64) -> u64 {
    CURRENT_JIT_EPOCH.with(|c| {
        let prev = c.get();
        c.set(epoch);
        prev
    })
}

pub fn active_alloc_epoch() -> u64 {
    let sb = crate::rt::plugin_sandbox::current_epoch();
    if sb != 0 { sb } else { CURRENT_JIT_EPOCH.with(|c| c.get()) }
}

#[derive(Clone, Default)]
pub enum VecStore {
    #[default]
    Empty,
    Scalars(Vec<i64>),
    Strings(Vec<(u64, u64)>),
}

struct VecMeta {
    free: Vec<usize>,
    epochs: Vec<u64>,
    recycled_scalars: Vec<Vec<i64>>,
    recycled_strs: Vec<Vec<(u64, u64)>>,
}

static VEC_TABLE: OnceLock<SpinMutex<Vec<VecStore>>> = OnceLock::new();
static VEC_META: OnceLock<SpinMutex<VecMeta>> = OnceLock::new();

pub fn vecs() -> &'static SpinMutex<Vec<VecStore>> {
    VEC_TABLE.get_or_init(|| { let mut v = Vec::with_capacity(64); v.push(VecStore::Empty); SpinMutex::new(v) })
}

fn vec_meta() -> &'static SpinMutex<VecMeta> {
    VEC_META.get_or_init(|| SpinMutex::new(VecMeta {
        free: Vec::new(), epochs: vec![0],
        recycled_scalars: Vec::with_capacity(64), recycled_strs: Vec::with_capacity(16),
    }))
}

fn recycle_vec_store(meta: &mut VecMeta, slot: VecStore) {
    match slot {
        VecStore::Scalars(mut v) => { v.clear(); if v.capacity() <= 4096 && meta.recycled_scalars.len() < 64 { meta.recycled_scalars.push(v); } }
        VecStore::Strings(mut v) => { v.clear(); if v.capacity() <= 4096 && meta.recycled_strs.len() < 64 { meta.recycled_strs.push(v); } }
        VecStore::Empty => {}
    }
}

fn insert_vec_slot(g: &mut Vec<VecStore>, m: &mut VecMeta, epoch: u64, item: VecStore) -> u64 {
    while let Some(idx) = m.free.pop() {
        if idx > 0 && idx < g.len() && matches!(g[idx], VecStore::Empty) {
            g[idx] = item;
            if idx < m.epochs.len() { m.epochs[idx] = epoch; }
            return idx as u64;
        }
    }
    let id = g.len() as u64;
    g.push(item);
    m.epochs.resize(g.len(), 0);
    m.epochs[id as usize] = epoch;
    id
}

pub fn alloc_new_vec(is_str: bool) -> u64 {
    let epoch = active_alloc_epoch();
    let (mut g, mut m) = (vecs().lock(), vec_meta().lock());
    let item = if is_str { VecStore::Strings(m.recycled_strs.pop().unwrap_or_default()) }
        else { VecStore::Scalars(m.recycled_scalars.pop().unwrap_or_default()) };
    insert_vec_slot(&mut g, &mut m, epoch, item)
}

fn alloc_vec_slot(item: VecStore) -> u64 {
    let epoch = active_alloc_epoch();
    let (mut g, mut m) = (vecs().lock(), vec_meta().lock());
    insert_vec_slot(&mut g, &mut m, epoch, item)
}

pub fn free_vec_slot(handle: u64) {
    if handle == 0 { return; }
    let mut g = vecs().lock();
    let idx = handle as usize;
    if let Some(slot) = g.get_mut(idx) {
        if !matches!(slot, VecStore::Empty) {
            let old = std::mem::take(slot);
            let mut m = vec_meta().lock();
            recycle_vec_store(&mut m, old);
            m.free.push(idx);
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
    match vecs().lock().get(handle as usize) { Some(VecStore::Scalars(v)) => v.clone(), _ => Vec::new() }
}

pub fn reset_str_and_vec_arenas() {
    store_str::reset_str_arenas();
    if let Some(tbl) = VEC_TABLE.get() {
        let mut g = tbl.lock();
        if let Some(meta) = VEC_META.get() {
            let mut m = meta.lock();
            m.free.clear(); m.epochs.clear(); m.epochs.push(0);
            m.recycled_scalars.clear(); m.recycled_strs.clear();
        }
        g.clear(); g.push(VecStore::Empty); g.shrink_to(64);
    }
}

pub fn reclaim_str_and_vec_epoch(epoch: u64) {
    if epoch == 0 { return; }
    store_str::reclaim_str_epoch(epoch);
    if let (Some(tbl), Some(meta)) = (VEC_TABLE.get(), VEC_META.get()) {
        let (mut g, mut m) = (tbl.lock(), meta.lock());
        for idx in 1..g.len().min(m.epochs.len()) {
            if m.epochs[idx] == epoch && !matches!(g[idx], VecStore::Empty) {
                let old = std::mem::take(&mut g[idx]);
                recycle_vec_store(&mut m, old);
                m.epochs[idx] = 0;
                m.free.push(idx);
            }
        }
    }
}

pub fn ephemeral_arena_counts() -> (usize, usize, usize) {
    let (sa, st) = store_str::str_arena_counts();
    let vs = VEC_TABLE.get().map_or(0, |t| t.lock().iter().filter(|x| !matches!(x, VecStore::Empty)).count());
    (sa, vs, st)
}

