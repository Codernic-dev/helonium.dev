// SPDX-License-Identifier: Apache-2.0

use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::OnceLock;
use crate::rt::spin::SpinMutex;

const SHARD_COUNT: usize = 16;

struct BytesSlot {
    epoch: u64,
    buf: Vec<u8>,
}

#[derive(Default)]
struct BytesShard {
    slots: Vec<Option<BytesSlot>>,
    free: Vec<usize>,
}

static SHARDS: OnceLock<[SpinMutex<BytesShard>; SHARD_COUNT]> = OnceLock::new();
static NEXT_SHARD: AtomicUsize = AtomicUsize::new(0);

fn shards() -> &'static [SpinMutex<BytesShard>; SHARD_COUNT] {
    SHARDS.get_or_init(|| std::array::from_fn(|_| SpinMutex::new(BytesShard::default())))
}

#[inline]
fn decode_handle(handle: u64) -> Option<(usize, usize)> {
    let raw = (handle >> 4) as usize;
    if raw == 0 {
        return None;
    }
    Some(((handle & 15) as usize, raw - 1))
}

#[inline]
fn encode_handle(shard: usize, idx: usize) -> u64 {
    (((idx as u64) + 1) << 4) | ((shard & 15) as u64)
}

fn can_read_slot(slot: &BytesSlot, handle: u64) -> bool {
    let cur = crate::rt::plugin_sandbox::current_epoch();
    if cur == 0 || !crate::rt::plugin_sandbox::is_pure_sandbox() {
        return true;
    }
    slot.epoch == cur || handle == crate::rt::plugin_sandbox::get_input_bytes_handle()
}

pub fn alloc_bytes_buf(buf: Vec<u8>) -> u64 {
    if !crate::rt::plugin_sandbox::charge_memory(buf.len()) {
        return 0;
    }
    let epoch = crate::rt::plugin_sandbox::current_epoch();
    let shard_idx = NEXT_SHARD.fetch_add(1, Ordering::Relaxed) & (SHARD_COUNT - 1);
    let mut g = shards()[shard_idx].lock();
    let idx = if let Some(free_idx) = g.free.pop() {
        g.slots[free_idx] = Some(BytesSlot { epoch, buf });
        free_idx
    } else {
        let i = g.slots.len();
        g.slots.push(Some(BytesSlot { epoch, buf }));
        i
    };
    encode_handle(shard_idx, idx)
}

pub fn free_bytes_buf(handle: u64) {
    let Some((shard_idx, idx)) = decode_handle(handle) else { return };
    let cur = crate::rt::plugin_sandbox::current_epoch();
    if cur != 0 && handle == crate::rt::plugin_sandbox::get_input_bytes_handle() {
        return;
    }
    let mut g = shards()[shard_idx].lock();
    if let Some(Some(slot)) = g.slots.get(idx) {
        if cur != 0 && crate::rt::plugin_sandbox::is_pure_sandbox() && slot.epoch != cur {
            return;
        }
        g.slots[idx] = None;
        g.free.push(idx);
    }
}

pub fn reset_all_bytes_shards() {
    let Some(all) = SHARDS.get() else { return };
    for shard in all {
        let mut g = shard.lock();
        g.slots.clear();
        g.slots.shrink_to(64);
        g.free.clear();
        g.free.shrink_to(64);
    }
}

pub fn read_bytes_buf(handle: u64) -> Vec<u8> {
    if handle == 0 {
        return Vec::new();
    }
    with_bytes_buf(handle, |b| b.to_vec()).unwrap_or_default()
}

pub fn with_bytes_buf<R>(handle: u64, f: impl FnOnce(&[u8]) -> R) -> Option<R> {
    if handle == 0 {
        return Some(f(&[]));
    }
    let (shard_idx, idx) = decode_handle(handle)?;
    let g = shards()[shard_idx].lock();
    let slot = g.slots.get(idx)?.as_ref()?;
    if !can_read_slot(slot, handle) {
        return None;
    }
    Some(f(slot.buf.as_slice()))
}

pub fn with_bytes_buf_mut<R>(handle: u64, f: impl FnOnce(&mut Vec<u8>) -> R) -> Option<R> {
    let (shard_idx, idx) = decode_handle(handle)?;
    let cur = crate::rt::plugin_sandbox::current_epoch();
    let mut g = shards()[shard_idx].lock();
    let slot = g.slots.get_mut(idx)?.as_mut()?;
    if cur != 0 && slot.epoch != cur {
        return None;
    }
    Some(f(&mut slot.buf))
}

pub fn promote_epoch(handle: u64, from_epoch: u64, to_epoch: u64) {
    let Some((shard_idx, idx)) = decode_handle(handle) else { return; };
    let mut g = shards()[shard_idx].lock();
    if let Some(Some(slot)) = g.slots.get_mut(idx) {
        if slot.epoch == from_epoch {
            slot.epoch = to_epoch;
        }
    }
}

pub fn reclaim_epoch(epoch: u64) {
    if epoch == 0 {
        return;
    }
    for shard in shards() {
        let mut g = shard.lock();
        for idx in 0..g.slots.len() {
            if g.slots[idx].as_ref().is_some_and(|s| s.epoch == epoch) {
                g.slots[idx] = None;
                g.free.push(idx);
            }
        }
    }
}

pub fn alloc_bytes(buf: impl Into<Vec<u8>>) -> u64 {
    alloc_bytes_buf(buf.into())
}

pub fn read_bytes(handle: u64) -> Vec<u8> {
    read_bytes_buf(handle)
}

pub fn bytes_ptr_len(handle: u64, elem_bytes: usize) -> (u64, u64) {
    let stride = elem_bytes.max(1);
    with_bytes_buf(handle, |b| (b.as_ptr() as usize as u64, (b.len() / stride) as u64))
        .unwrap_or((0, 0))
}
