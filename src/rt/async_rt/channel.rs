// SPDX-License-Identifier: Apache-2.0

use std::collections::VecDeque;
use std::sync::{Arc, Condvar, Mutex, OnceLock};
use std::time::{Duration, Instant};

use crate::rt::alloc_rt_str;
use crate::rt::ffi::slice_to_str;

#[derive(Default)]
pub struct ChanQueue {
    pub items: VecDeque<Vec<u64>>,
    pub capacity: usize,
    pub closed: bool,
}

#[derive(Clone)]
pub struct ChanPair {
    pub inner: Arc<(Mutex<ChanQueue>, Condvar, Condvar)>,
}

impl ChanPair {
    fn with_capacity(capacity: usize) -> Self {
        let q = ChanQueue { items: VecDeque::new(), capacity, closed: false };
        Self { inner: Arc::new((Mutex::new(q), Condvar::new(), Condvar::new())) }
    }
}

static CHANNELS: OnceLock<Mutex<Vec<ChanPair>>> = OnceLock::new();

pub fn channels() -> &'static Mutex<Vec<ChanPair>> {
    CHANNELS.get_or_init(|| {
        let mut v = Vec::with_capacity(32);
        v.push(ChanPair::with_capacity(0));
        Mutex::new(v)
    })
}

pub fn new_chan_with_cap(cap: usize) -> u64 {
    let mut g = channels().lock().unwrap_or_else(|e| e.into_inner());
    let id = g.len() as u64;
    g.push(ChanPair::with_capacity(cap));
    crate::rt::containers::async_slab::new_multi_chan();
    id
}

pub fn new_chan() -> u64 {
    new_chan_with_cap(0)
}

fn get_chan(ch: usize) -> Option<ChanPair> {
    channels().lock().unwrap_or_else(|e| e.into_inner()).get(ch).cloned()
}

pub fn send_slots(ch: usize, slots: Vec<u64>, block: bool) -> bool {
    let Some(cp) = get_chan(ch) else { return false; };
    let mut q = cp.inner.0.lock().unwrap_or_else(|e| e.into_inner());
    while q.capacity > 0 && q.items.len() >= q.capacity && !q.closed {
        if !block { return false; }
        q = cp.inner.2.wait(q).unwrap_or_else(|e| e.into_inner());
    }
    if q.closed { return false; }
    q.items.push_back(slots);
    cp.inner.1.notify_one();
    true
}

pub fn send_scalar(ch: usize, val: u64) {
    let _ = send_slots(ch, vec![val, 0], true);
}

pub fn send_str(ch: usize, s_ptr: u64, s_len: u64) {
    let s = slice_to_str(s_ptr, s_len).to_owned();
    let (p, l) = alloc_rt_str(s);
    let _ = send_slots(ch, vec![p, l], true);
}

pub fn recv_slots(ch: usize) -> Option<Vec<u64>> {
    let cp = get_chan(ch)?;
    let mut q = cp.inner.0.lock().unwrap_or_else(|e| e.into_inner());
    while q.items.is_empty() && !q.closed {
        q = cp.inner.1.wait(q).unwrap_or_else(|e| e.into_inner());
    }
    let item = q.items.pop_front();
    if item.is_some() { cp.inner.2.notify_one(); }
    item
}

pub fn try_recv_slots(ch: usize) -> Option<Vec<u64>> {
    let cp = get_chan(ch)?;
    let mut q = cp.inner.0.lock().unwrap_or_else(|e| e.into_inner());
    let item = q.items.pop_front();
    if item.is_some() { cp.inner.2.notify_one(); }
    item
}

pub fn recv_timeout_slots(ch: usize, ms: u64) -> Option<Vec<u64>> {
    let cp = get_chan(ch)?;
    let deadline = Instant::now() + Duration::from_millis(ms);
    let mut q = cp.inner.0.lock().unwrap_or_else(|e| e.into_inner());
    while q.items.is_empty() && !q.closed {
        let rem = deadline.checked_duration_since(Instant::now())?;
        let (nq, res) = cp.inner.1.wait_timeout(q, rem).unwrap_or_else(|e| e.into_inner());
        q = nq;
        if res.timed_out() && q.items.is_empty() { return None; }
    }
    let item = q.items.pop_front();
    if item.is_some() { cp.inner.2.notify_one(); }
    item
}

pub fn recv_pair(ch: usize) -> (u64, u64) {
    recv_slots(ch).map_or((0, 0), |v| (v.first().copied().unwrap_or(0), v.get(1).copied().unwrap_or(0)))
}

pub fn close_chan(ch: usize) {
    if let Some(cp) = get_chan(ch) {
        let mut q = cp.inner.0.lock().unwrap_or_else(|e| e.into_inner());
        q.closed = true;
        cp.inner.1.notify_all();
        cp.inner.2.notify_all();
    }
}

pub fn is_closed(ch: usize) -> bool {
    get_chan(ch).is_some_and(|cp| cp.inner.0.lock().unwrap_or_else(|e| e.into_inner()).closed)
}

pub fn chan_len(ch: usize) -> usize {
    get_chan(ch).map_or(0, |cp| cp.inner.0.lock().unwrap_or_else(|e| e.into_inner()).items.len())
}
