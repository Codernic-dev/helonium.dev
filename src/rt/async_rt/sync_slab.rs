// SPDX-License-Identifier: Apache-2.0

use std::sync::{Arc, Mutex, OnceLock, RwLock};

use crate::rt::containers::staging;
use crate::rt::ffi::{call_task_trampoline, read_arg, write_ret};

type SlotMutex = Arc<Mutex<Vec<u64>>>;
type SlotRwLock = Arc<RwLock<Vec<u64>>>;

static SHARED_SLOTS: OnceLock<Mutex<Vec<SlotMutex>>> = OnceLock::new();
static RWLOCK_SLOTS: OnceLock<Mutex<Vec<SlotRwLock>>> = OnceLock::new();
static CLOSURE_ENVS: OnceLock<Mutex<Vec<Box<[u64]>>>> = OnceLock::new();

pub(super) fn shared_table() -> &'static Mutex<Vec<SlotMutex>> {
    SHARED_SLOTS.get_or_init(|| {
        let mut v = Vec::with_capacity(64);
        v.push(Arc::new(Mutex::new(Vec::new())));
        Mutex::new(v)
    })
}

pub(super) fn rwlock_table() -> &'static Mutex<Vec<SlotRwLock>> {
    RWLOCK_SLOTS.get_or_init(|| {
        let mut v = Vec::with_capacity(64);
        v.push(Arc::new(RwLock::new(Vec::new())));
        Mutex::new(v)
    })
}

pub fn alloc_closure_env(slots: Vec<u64>) -> u64 {
    if slots.is_empty() {
        return 0;
    }
    let mut boxed = slots.into_boxed_slice();
    let ptr = boxed.as_mut_ptr() as usize as u64;
    let tbl = CLOSURE_ENVS.get_or_init(|| Mutex::new(Vec::with_capacity(64)));
    tbl.lock().unwrap_or_else(|e| e.into_inner()).push(boxed);
    ptr
}

pub fn heap_clone_ptr(src_ptr: u64, slots: usize) -> u64 {
    if src_ptr == 0 || slots == 0 || slots > 4096 {
        return src_ptr;
    }
    let out: Vec<u64> = (0..slots).map(|i| read_arg(src_ptr as usize, i)).collect();
    alloc_closure_env(out)
}

pub fn shared_new(slots: Vec<u64>) -> u64 {
    let mut g = shared_table().lock().unwrap_or_else(|e| e.into_inner());
    let id = g.len() as u64;
    g.push(Arc::new(Mutex::new(slots)));
    id
}

pub fn shared_get(id: u64) -> Vec<u64> {
    let entry = shared_table().lock().unwrap_or_else(|e| e.into_inner()).get(id as usize).cloned();
    entry.map(|a| a.lock().unwrap_or_else(|e| e.into_inner()).clone()).unwrap_or_default()
}

pub fn shared_set(id: u64, slots: Vec<u64>) {
    let entry = shared_table().lock().unwrap_or_else(|e| e.into_inner()).get(id as usize).cloned();
    if let Some(a) = entry {
        *a.lock().unwrap_or_else(|e| e.into_inner()) = slots;
    }
}

pub fn rwlock_new(slots: Vec<u64>) -> u64 {
    let mut g = rwlock_table().lock().unwrap_or_else(|e| e.into_inner());
    let id = g.len() as u64;
    g.push(Arc::new(RwLock::new(slots)));
    id
}

pub fn rwlock_get(id: u64) -> Vec<u64> {
    let entry = rwlock_table().lock().unwrap_or_else(|e| e.into_inner()).get(id as usize).cloned();
    entry.map(|a| a.read().unwrap_or_else(|e| e.into_inner()).clone()).unwrap_or_default()
}

pub fn rwlock_set(id: u64, slots: Vec<u64>) {
    let entry = rwlock_table().lock().unwrap_or_else(|e| e.into_inner()).get(id as usize).cloned();
    if let Some(a) = entry {
        *a.write().unwrap_or_else(|e| e.into_inner()) = slots;
    }
}

pub(super) fn invoke_with_ptr(
    tramp_addr: usize,
    fn_addr: usize,
    env_ptr: u64,
    data_ptr: u64,
    is_agg_ret: bool,
    ret_slots: usize,
    rets_ptr: usize,
) -> u64 {
    let mut sret_buf = vec![0u64; ret_slots.max(4)];
    let mut pair_out = [0u64; 4];
    let mut ir_args = [0u64; 16];
    if is_agg_ret {
        ir_args[0] = sret_buf.as_mut_ptr() as usize as u64;
        ir_args[1] = env_ptr;
        ir_args[2] = data_ptr;
        let _ = call_task_trampoline(tramp_addr, fn_addr, &ir_args, &mut pair_out);
        staging::stage_set(&sret_buf[..ret_slots]);
        if ret_slots > 0 { write_ret(rets_ptr, 0, sret_buf[0]); }
        if ret_slots >= 2 { write_ret(rets_ptr, 1, sret_buf[1]); }
        sret_buf.first().copied().unwrap_or(0)
    } else {
        ir_args[0] = env_ptr;
        ir_args[1] = data_ptr;
        let r = call_task_trampoline(tramp_addr, fn_addr, &ir_args, &mut pair_out);
        write_ret(rets_ptr, 0, r);
        r
    }
}

pub fn shared_with(args_ptr: usize, rets_ptr: usize) -> u64 {
    let id = read_arg(args_ptr, 0) as usize;
    let tramp_addr = read_arg(args_ptr, 1) as usize;
    let fn_addr = read_arg(args_ptr, 2) as usize;
    let env_ptr = read_arg(args_ptr, 3);
    let is_agg_ret = read_arg(args_ptr, 4) != 0;
    let ret_slots = read_arg(args_ptr, 5) as usize;
    let entry = shared_table().lock().unwrap_or_else(|e| e.into_inner()).get(id).cloned();
    let Some(arc) = entry else { return 0 };
    let mut guard = arc.lock().unwrap_or_else(|e| e.into_inner());
    let data_ptr = guard.as_mut_ptr() as usize as u64;
    invoke_with_ptr(tramp_addr, fn_addr, env_ptr, data_ptr, is_agg_ret, ret_slots, rets_ptr)
}

pub fn rwlock_access(args_ptr: usize, rets_ptr: usize, write: bool) -> u64 {
    let id = read_arg(args_ptr, 0) as usize;
    let tramp_addr = read_arg(args_ptr, 1) as usize;
    let fn_addr = read_arg(args_ptr, 2) as usize;
    let env_ptr = read_arg(args_ptr, 3);
    let is_agg_ret = read_arg(args_ptr, 4) != 0;
    let ret_slots = read_arg(args_ptr, 5) as usize;
    let entry = rwlock_table().lock().unwrap_or_else(|e| e.into_inner()).get(id).cloned();
    let Some(arc) = entry else { return 0 };
    if write {
        let mut guard = arc.write().unwrap_or_else(|e| e.into_inner());
        let data_ptr = guard.as_mut_ptr() as usize as u64;
        invoke_with_ptr(tramp_addr, fn_addr, env_ptr, data_ptr, is_agg_ret, ret_slots, rets_ptr)
    } else {
        let guard = arc.read().unwrap_or_else(|e| e.into_inner());
        let data_ptr = guard.as_ptr() as usize as u64;
        invoke_with_ptr(tramp_addr, fn_addr, env_ptr, data_ptr, is_agg_ret, ret_slots, rets_ptr)
    }
}
