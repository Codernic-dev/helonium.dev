// SPDX-License-Identifier: Apache-2.0

use std::collections::HashMap;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::Mutex;

struct MultiSlotVec {
    elem_slots: usize,
    data: Vec<u64>,
}

impl MultiSlotVec {
    fn stride(&self) -> usize {
        self.elem_slots.max(1)
    }

    fn count(&self) -> usize {
        self.data.len() / self.stride()
    }
}

const MULTI_VEC_TAG: u64 = 1u64 << 62;
static NEXT_VEC_ID: AtomicU64 = AtomicU64::new(1);
static VEC_SLAB: Mutex<Option<HashMap<u64, MultiSlotVec>>> = Mutex::new(None);

fn with_slab<F, R>(f: F) -> Option<R>
where
    F: FnOnce(&mut HashMap<u64, MultiSlotVec>) -> R,
{
    let mut guard = VEC_SLAB.lock().unwrap_or_else(|e| e.into_inner());
    let slab = guard.get_or_insert_with(HashMap::new);
    Some(f(slab))
}

pub fn vec_multi_new(elem_slots: usize) -> u64 {
    let id = MULTI_VEC_TAG | NEXT_VEC_ID.fetch_add(1, Ordering::Relaxed);
    with_slab(|slab| {
        slab.insert(id, MultiSlotVec { elem_slots: elem_slots.max(1), data: Vec::new() });
    });
    id
}

pub fn vec_multi_push(handle: u64, slots: Vec<u64>) {
    with_slab(|slab| {
        if let Some(v) = slab.get_mut(&handle) {
            let stride = v.stride();
            let take = slots.len().min(stride);
            v.data.extend_from_slice(&slots[..take]);
            for _ in take..stride {
                v.data.push(0);
            }
        }
    });
}

pub fn vec_multi_len(handle: u64) -> usize {
    if (handle & MULTI_VEC_TAG) == 0 { return 0; }
    with_slab(|slab| slab.get(&handle).map(|v| v.count()).unwrap_or(0)).unwrap_or(0)
}

pub fn vec_any_len(handle: u64) -> usize {
    if (handle & MULTI_VEC_TAG) != 0 {
        return vec_multi_len(handle);
    }
    let g = crate::rt::store::vecs().lock();
    match g.get(handle as usize) {
        Some(crate::rt::store::VecStore::Strings(v)) => v.len(),
        Some(crate::rt::store::VecStore::Scalars(v)) => v.len(),
        _ => 0,
    }
}

pub fn vec_multi_get(handle: u64, idx: usize) -> Option<Vec<u64>> {
    with_slab(|slab| {
        let v = slab.get(&handle)?;
        let stride = v.stride();
        let start = idx.checked_mul(stride)?;
        let slice = v.data.get(start..start + stride)?;
        Some(slice.to_vec())
    })
    .flatten()
}

pub fn vec_multi_set(handle: u64, idx: usize, slots: Vec<u64>) -> bool {
    if (handle & MULTI_VEC_TAG) == 0 {
        if slots.len() < 2 { return false; }
        let s = crate::rt::ffi::slice_to_str(slots[0], slots[1]).to_owned();
        let pair = crate::rt::store::alloc_rt_str(s);
        let mut g = crate::rt::store::vecs().lock();
        if let Some(crate::rt::store::VecStore::Strings(v)) = g.get_mut(handle as usize) {
            if let Some(cell) = v.get_mut(idx) { *cell = pair; return true; }
        }
        return false;
    }
    with_slab(|slab| {
        if let Some(v) = slab.get_mut(&handle) {
            let stride = v.stride();
            if idx < v.count() {
                let start = idx * stride;
                let n = slots.len().min(stride);
                v.data[start..start + n].copy_from_slice(&slots[..n]);
                return true;
            }
        }
        false
    })
    .unwrap_or(false)
}

pub fn vec_multi_remove(handle: u64, idx: usize) -> Option<Vec<u64>> {
    with_slab(|slab| {
        let v = slab.get_mut(&handle)?;
        let stride = v.stride();
        if idx >= v.count() {
            return None;
        }
        let start = idx * stride;
        Some(v.data.drain(start..start + stride).collect())
    })
    .flatten()
}

pub fn vec_multi_pop_opt(handle: u64) -> Option<Vec<u64>> {
    with_slab(|slab| {
        let v = slab.get_mut(&handle)?;
        let stride = v.stride();
        if v.data.len() < stride {
            return None;
        }
        let start = v.data.len() - stride;
        Some(v.data.drain(start..).collect())
    })
    .flatten()
}

pub fn vec_multi_clear(handle: u64) {
    with_slab(|slab| {
        if let Some(v) = slab.get_mut(&handle) {
            v.data.clear();
        }
    });
}

pub fn vec_multi_free(handle: u64) {
    if handle == 0 { return; }
    if (handle & MULTI_VEC_TAG) != 0 {
        with_slab(|slab| { slab.remove(&handle); });
        return;
    }
    crate::rt::store::free_vec_slot(handle);
}

pub fn reset_vec_slab() {
    with_slab(|slab| { slab.clear(); slab.shrink_to(64); });
}

pub fn read_vec_strs(vec_h: u64) -> Vec<String> {
    let len = vec_multi_len(vec_h);
    if len > 0 {
        let mut out = Vec::with_capacity(len);
        for i in 0..len {
            if let Some(slots) = vec_multi_get(vec_h, i) {
                if slots.len() >= 2 {
                    out.push(crate::rt::ffi::slice_to_str(slots[0], slots[1]).to_string());
                } else if let Some(&s_h) = slots.first() {
                    out.push(crate::rt::store::read_str(s_h));
                }
            }
        }
        return out;
    }
    let g = crate::rt::store::vecs().lock();
    match g.get(vec_h as usize) {
        Some(crate::rt::store::VecStore::Strings(pairs)) => {
            pairs.iter().map(|&(p, l)| crate::rt::ffi::slice_to_str(p, l).to_string()).collect()
        }
        Some(crate::rt::store::VecStore::Scalars(ids)) => {
            ids.iter().map(|&id| crate::rt::store::read_str(id as u64)).collect()
        }
        _ => Vec::new(),
    }
}
