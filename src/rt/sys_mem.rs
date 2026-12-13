// SPDX-License-Identifier: Apache-2.0

use std::sync::atomic::{AtomicI64, Ordering};
use std::sync::Mutex;
use crate::rt::ffi::{read_arg, write_ret};
use crate::rt::store::alloc_rt_str;

static REGIONS: Mutex<Vec<Option<Vec<u8>>>> = Mutex::new(Vec::new());

pub fn region_alloc(size_bytes: i64) -> i64 {
    if size_bytes <= 0 || size_bytes > 256 * 1024 * 1024 {
        return 0;
    }
    let mut reg = REGIONS.lock().unwrap_or_else(|e| e.into_inner());
    let buf = vec![0u8; size_bytes as usize];
    for (i, slot) in reg.iter_mut().enumerate() {
        if slot.is_none() {
            *slot = Some(buf);
            return (i + 1) as i64;
        }
    }
    reg.push(Some(buf));
    reg.len() as i64
}

pub fn region_free(handle: i64) -> bool {
    if handle <= 0 {
        return false;
    }
    let idx = (handle - 1) as usize;
    let mut reg = REGIONS.lock().unwrap_or_else(|e| e.into_inner());
    if idx < reg.len() && reg[idx].is_some() {
        reg[idx] = None;
        true
    } else {
        false
    }
}

pub fn read_u8(handle: i64, offset: i64) -> i64 {
    if handle <= 0 || offset < 0 {
        return -1;
    }
    let idx = (handle - 1) as usize;
    let off = offset as usize;
    let reg = REGIONS.lock().unwrap_or_else(|e| e.into_inner());
    match reg.get(idx).and_then(|s| s.as_ref()) {
        Some(buf) if off < buf.len() => buf[off] as i64,
        _ => -1,
    }
}

pub fn write_u8(handle: i64, offset: i64, byte: i64) {
    if handle <= 0 || offset < 0 {
        return;
    }
    let idx = (handle - 1) as usize;
    let off = offset as usize;
    let mut reg = REGIONS.lock().unwrap_or_else(|e| e.into_inner());
    if let Some(buf) = reg.get_mut(idx).and_then(|s| s.as_mut()) {
        if off < buf.len() {
            buf[off] = (byte & 0xff) as u8;
        }
    }
}

pub fn read_i64_le(handle: i64, offset: i64) -> i64 {
    if handle <= 0 || offset < 0 {
        return 0;
    }
    let idx = (handle - 1) as usize;
    let off = offset as usize;
    let reg = REGIONS.lock().unwrap_or_else(|e| e.into_inner());
    match reg.get(idx).and_then(|s| s.as_ref()) {
        Some(buf) if off + 8 <= buf.len() => {
            let mut arr = [0u8; 8];
            arr.copy_from_slice(&buf[off..off + 8]);
            i64::from_le_bytes(arr)
        }
        _ => 0,
    }
}

pub fn write_i64_le(handle: i64, offset: i64, val: i64) {
    if handle <= 0 || offset < 0 {
        return;
    }
    let idx = (handle - 1) as usize;
    let off = offset as usize;
    let mut reg = REGIONS.lock().unwrap_or_else(|e| e.into_inner());
    if let Some(buf) = reg.get_mut(idx).and_then(|s| s.as_mut()) {
        if off + 8 <= buf.len() {
            buf[off..off + 8].copy_from_slice(&val.to_le_bytes());
        }
    }
}

const ATOMIC_SLOTS: usize = 1024;
static ATOMICS: [AtomicI64; ATOMIC_SLOTS] = [const { AtomicI64::new(0) }; ATOMIC_SLOTS];

fn get_slot(slot: i64) -> usize {
    (slot.unsigned_abs() as usize) % ATOMIC_SLOTS
}

pub fn atomic_load(slot: i64) -> i64 {
    ATOMICS[get_slot(slot)].load(Ordering::SeqCst)
}

pub fn atomic_store(slot: i64, val: i64) {
    ATOMICS[get_slot(slot)].store(val, Ordering::SeqCst);
}

pub fn atomic_cas(slot: i64, expected: i64, desired: i64) -> bool {
    ATOMICS[get_slot(slot)]
        .compare_exchange(expected, desired, Ordering::SeqCst, Ordering::SeqCst)
        .is_ok()
}

pub fn host_arch() -> &'static str {
    std::env::consts::ARCH
}

pub fn region_ptr_len(handle: i64) -> (u64, u64) {
    if handle <= 0 {
        return (0, 0);
    }
    let idx = (handle - 1) as usize;
    let reg = REGIONS.lock().unwrap_or_else(|e| e.into_inner());
    match reg.get(idx).and_then(|s| s.as_ref()) {
        Some(buf) => (buf.as_ptr() as usize as u64, buf.len() as u64),
        None => (0, 0),
    }
}

pub fn dispatch(op: u64, args_ptr: usize, rets_ptr: usize) -> u64 {
    match op {
        270 => region_alloc(read_arg(args_ptr, 0) as i64) as u64,
        271 => u64::from(region_free(read_arg(args_ptr, 0) as i64)),
        272 => read_u8(read_arg(args_ptr, 0) as i64, read_arg(args_ptr, 1) as i64) as u64,
        273 => {
            write_u8(read_arg(args_ptr, 0) as i64, read_arg(args_ptr, 1) as i64, read_arg(args_ptr, 2) as i64);
            0
        }
        274 => read_i64_le(read_arg(args_ptr, 0) as i64, read_arg(args_ptr, 1) as i64) as u64,
        275 => {
            write_i64_le(read_arg(args_ptr, 0) as i64, read_arg(args_ptr, 1) as i64, read_arg(args_ptr, 2) as i64);
            0
        }
        276 => atomic_load(read_arg(args_ptr, 0) as i64) as u64,
        277 => {
            atomic_store(read_arg(args_ptr, 0) as i64, read_arg(args_ptr, 1) as i64);
            0
        }
        278 => {
            let (s, e, d) = (read_arg(args_ptr, 0) as i64, read_arg(args_ptr, 1) as i64, read_arg(args_ptr, 2) as i64);
            u64::from(atomic_cas(s, e, d))
        }
        279 => {
            let (p, l) = alloc_rt_str(host_arch());
            write_ret(rets_ptr, 0, p);
            write_ret(rets_ptr, 1, l);
            0
        }
        _ => 0,
    }
}
