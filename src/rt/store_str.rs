// SPDX-License-Identifier: Apache-2.0

use std::cell::RefCell;
use std::sync::{Mutex, OnceLock};

use crate::rt::spin::SpinMutex;
use super::active_alloc_epoch;

type StrArena = SpinMutex<Vec<(u64, Box<[u8]>)>>;
static STR_ARENA: OnceLock<StrArena> = OnceLock::new();
static STR_TABLE: OnceLock<Mutex<Vec<(u64, String)>>> = OnceLock::new();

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

pub fn alloc_rt_boxed(boxed: Box<[u8]>) -> (u64, u64) {
    if boxed.is_empty() || !crate::rt::plugin_sandbox::charge_memory(boxed.len()) {
        static EMPTY: [u8; 1] = [0];
        return (EMPTY.as_ptr() as usize as u64, 0);
    }
    let epoch = active_alloc_epoch();
    let (ptr, len) = (boxed.as_ptr() as usize as u64, boxed.len() as u64);
    STR_ARENA.get_or_init(|| SpinMutex::new(Vec::with_capacity(256))).lock().push((epoch, boxed));
    (ptr, len)
}

pub fn alloc_rt_bytes(bytes: &[u8]) -> (u64, u64) {
    if bytes.is_empty() {
        static EMPTY: [u8; 1] = [0];
        return (EMPTY.as_ptr() as usize as u64, 0);
    }
    alloc_rt_boxed(Box::<[u8]>::from(bytes))
}

pub fn alloc_rt_str(s: impl Into<String>) -> (u64, u64) {
    alloc_rt_boxed(s.into().into_boxed_str().into_boxed_bytes())
}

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
        for (_, b) in arena.lock().iter() {
            if b.as_ptr() as usize as u64 == h { return String::from_utf8_lossy(b).into_owned(); }
        }
    }
    String::new()
}

pub(super) fn reset_str_arenas() {
    if let Some(arena) = STR_ARENA.get() { let mut g = arena.lock(); g.clear(); g.shrink_to(256); }
    if let Some(st) = STR_TABLE.get() { let mut g = st.lock().unwrap_or_else(|e| e.into_inner()); g.clear(); g.push((0, String::new())); g.shrink_to(64); }
}

pub(super) fn reclaim_str_epoch(epoch: u64) {
    if let Some(arena) = STR_ARENA.get() { arena.lock().retain(|(ep, _)| *ep != epoch); }
    if let Some(st) = STR_TABLE.get() {
        for slot in st.lock().unwrap_or_else(|e| e.into_inner()).iter_mut().skip(1) {
            if slot.0 == epoch { *slot = (0, String::new()); }
        }
    }
}

pub(super) fn str_arena_counts() -> (usize, usize) {
    let sa = STR_ARENA.get().map_or(0, |a| a.lock().len());
    let st = STR_TABLE.get().map_or(0, |t| t.lock().unwrap_or_else(|e| e.into_inner()).iter().filter(|(ep, _)| *ep != 0).count());
    (sa, st)
}
