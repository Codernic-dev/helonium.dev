// SPDX-License-Identifier: Apache-2.0

use std::cell::{Cell, RefCell};
use std::sync::{Mutex, OnceLock};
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

type StrArena = Mutex<Vec<(u64, Box<[u8]>)>>;
static STR_ARENA: OnceLock<StrArena> = OnceLock::new();

pub fn alloc_rt_str(s: impl Into<String>) -> (u64, u64) {
    let s = s.into();
    if s.is_empty() || !crate::rt::plugin_sandbox::charge_memory(s.len()) {
        static EMPTY: [u8; 1] = [0];
        return (EMPTY.as_ptr() as usize as u64, 0);
    }
    let epoch = active_alloc_epoch();
    let boxed: Box<[u8]> = s.into_boxed_str().into_boxed_bytes();
    let ptr = boxed.as_ptr() as usize as u64;
    let len = boxed.len() as u64;
    let arena = STR_ARENA.get_or_init(|| Mutex::new(Vec::with_capacity(256)));
    arena.lock().unwrap_or_else(|e| e.into_inner()).push((epoch, boxed));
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

static VEC_EPOCHS: OnceLock<SpinMutex<Vec<u64>>> = OnceLock::new();
fn vec_epochs() -> &'static SpinMutex<Vec<u64>> {
    VEC_EPOCHS.get_or_init(|| SpinMutex::new(vec![0]))
}

fn alloc_vec_slot(item: VecStore) -> u64 {
    let epoch = active_alloc_epoch();
    let mut g = vecs().lock();
    let mut f = free_vec_list().lock();
    let mut ep = vec_epochs().lock();
    while let Some(idx) = f.pop() {
        if idx > 0 && idx < g.len() && matches!(g[idx], VecStore::Empty) {
            g[idx] = item;
            if idx < ep.len() { ep[idx] = epoch; }
            return idx as u64;
        }
    }
    let id = g.len() as u64;
    g.push(item);
    ep.resize(g.len(), 0);
    ep[id as usize] = epoch;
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
    match vecs().lock().get(handle as usize) { Some(VecStore::Scalars(v)) => v.clone(), _ => Vec::new() }
}

pub fn reset_str_and_vec_arenas() {
    if let Some(arena) = STR_ARENA.get() { let mut g = arena.lock().unwrap_or_else(|e| e.into_inner()); g.clear(); g.shrink_to(256); }
    if let Some(tbl) = VEC_TABLE.get() {
        let mut g = tbl.lock();
        if let Some(fl) = VEC_FREE.get() { fl.lock().clear(); }
        if let Some(ep) = VEC_EPOCHS.get() { let mut e = ep.lock(); e.clear(); e.push(0); }
        g.clear(); g.push(VecStore::Empty); g.shrink_to(64);
    }
    if let Some(st) = STR_TABLE.get() { let mut g = st.lock().unwrap_or_else(|e| e.into_inner()); g.clear(); g.push((0, String::new())); g.shrink_to(64); }
}

pub fn reclaim_str_and_vec_epoch(epoch: u64) {
    if epoch == 0 { return; }
    if let Some(arena) = STR_ARENA.get() { arena.lock().unwrap_or_else(|e| e.into_inner()).retain(|(ep, _)| *ep != epoch); }
    if let (Some(tbl), Some(ep_lock)) = (VEC_TABLE.get(), VEC_EPOCHS.get()) {
        let (mut g, mut fl, mut ep) = (tbl.lock(), free_vec_list().lock(), ep_lock.lock());
        for idx in 1..g.len().min(ep.len()) {
            if ep[idx] == epoch && !matches!(g[idx], VecStore::Empty) { g[idx] = VecStore::Empty; ep[idx] = 0; fl.push(idx); }
        }
    }
    if let Some(st) = STR_TABLE.get() {
        for slot in st.lock().unwrap_or_else(|e| e.into_inner()).iter_mut().skip(1) {
            if slot.0 == epoch { *slot = (0, String::new()); }
        }
    }
}

pub fn ephemeral_arena_counts() -> (usize, usize, usize) {
    let sa = STR_ARENA.get().map_or(0, |a| a.lock().unwrap_or_else(|e| e.into_inner()).len());
    let vs = VEC_TABLE.get().map_or(0, |t| t.lock().iter().filter(|x| !matches!(x, VecStore::Empty)).count());
    let st = STR_TABLE.get().map_or(0, |t| t.lock().unwrap_or_else(|e| e.into_inner()).iter().filter(|(ep, _)| *ep != 0).count());
    (sa, vs, st)
}

thread_local! {
    static OVERRIDE_ARGS: RefCell<Option<Vec<String>>> = const { RefCell::new(None) };
}

pub fn set_program_args(args: Vec<String>) {
    OVERRIDE_ARGS.with(|slot| *slot.borrow_mut() = Some(args));
}

pub fn get_program_args() -> Vec<String> {
    if let Some(v) = OVERRIDE_ARGS.with(|slot| slot.borrow().clone()) {
        return v;
    }
    std::env::args().collect()
}

static STR_TABLE: OnceLock<Mutex<Vec<(u64, String)>>> = OnceLock::new();

pub fn alloc_str(s: impl Into<String>) -> u64 {
    let (s, epoch) = (s.into(), active_alloc_epoch());
    let lock = STR_TABLE.get_or_init(|| Mutex::new(vec![(0, String::new())]));
    let mut g = lock.lock().unwrap_or_else(|e| e.into_inner());
    let id = g.len() as u64;
    g.push((epoch, s));
    id
}

pub fn read_str(h: u64) -> String {
    if h == 0 { return String::new(); }
    if let Some(lock) = STR_TABLE.get() {
        if let Some((_, s)) = lock.lock().unwrap_or_else(|e| e.into_inner()).get(h as usize) {
            return s.clone();
        }
    }
    if let Some(arena) = STR_ARENA.get() {
        for (_, b) in arena.lock().unwrap_or_else(|e| e.into_inner()).iter() {
            if b.as_ptr() as usize as u64 == h { return String::from_utf8_lossy(b).into_owned(); }
        }
    }
    String::new()
}

