// SPDX-License-Identifier: Apache-2.0

use std::collections::VecDeque;
use std::sync::{Arc, Condvar, Mutex, OnceLock};

#[derive(Clone)]
pub struct MultiChanPair {
    pub inner: Arc<(Mutex<VecDeque<Vec<u64>>>, Condvar)>,
}

impl MultiChanPair {
    fn new() -> Self {
        Self { inner: Arc::new((Mutex::new(VecDeque::new()), Condvar::new())) }
    }
}

static MULTI_CHANNELS: OnceLock<Mutex<Vec<MultiChanPair>>> = OnceLock::new();

fn multi_channels() -> &'static Mutex<Vec<MultiChanPair>> {
    MULTI_CHANNELS.get_or_init(|| {
        let mut v = Vec::with_capacity(32);
        v.push(MultiChanPair::new());
        Mutex::new(v)
    })
}

pub fn new_multi_chan() -> u64 {
    let mut g = multi_channels().lock().unwrap_or_else(|e| e.into_inner());
    let id = g.len() as u64;
    g.push(MultiChanPair::new());
    id
}

pub fn send_multi_slots(ch: usize, slots: Vec<u64>) {
    let cp = {
        let g = multi_channels().lock().unwrap_or_else(|e| e.into_inner());
        g.get(ch).cloned()
    };
    if let Some(cp) = cp {
        let mut q = cp.inner.0.lock().unwrap_or_else(|e| e.into_inner());
        q.push_back(slots);
        cp.inner.1.notify_one();
    }
}

pub fn recv_multi_slots(ch: usize) -> Vec<u64> {
    let cp = {
        let g = multi_channels().lock().unwrap_or_else(|e| e.into_inner());
        let Some(cp) = g.get(ch) else { return Vec::new(); };
        cp.clone()
    };
    let mut q = cp.inner.0.lock().unwrap_or_else(|e| e.into_inner());
    while q.is_empty() {
        q = cp.inner.1.wait(q).unwrap_or_else(|e| e.into_inner());
    }
    q.pop_front().unwrap_or_default()
}
