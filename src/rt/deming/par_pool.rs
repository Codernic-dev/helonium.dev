// SPDX-License-Identifier: Apache-2.0
//! Persistent worker pool for zero-spawn Deming SIMD/BLAS parallel loops.

use crate::sys_limits::SystemBudget;
use std::cell::Cell;
use std::sync::{Condvar, Mutex, OnceLock};

thread_local! {
    static IN_WORKER: Cell<bool> = const { Cell::new(false) };
}

struct WorkerGuard;
impl Drop for WorkerGuard {
    fn drop(&mut self) {
        IN_WORKER.with(|c| c.set(false));
    }
}

struct JobState {
    gen: u64,
    n: usize,
    active: usize,
    done: usize,
    fn_ptr: usize,
    tramp: Option<fn(usize, usize, usize)>,
}

struct ParPool {
    submit: Mutex<()>,
    mtx: Mutex<JobState>,
    job_cv: Condvar,
    done_cv: Condvar,
    nw: usize,
}

fn pool() -> &'static ParPool {
    static POOL: OnceLock<&'static ParPool> = OnceLock::new();
    POOL.get_or_init(|| {
        let nw = SystemBudget::for_host().max_worker_threads.max(1);
        let init = JobState { gen: 0, n: 0, active: 0, done: 0, fn_ptr: 0, tramp: None };
        let p = Box::leak(Box::new(ParPool {
            submit: Mutex::new(()),
            mtx: Mutex::new(init),
            job_cv: Condvar::new(),
            done_cv: Condvar::new(),
            nw,
        }));
        for wid in 0..nw {
            let pr: &'static ParPool = p;
            let _ = std::thread::Builder::new()
                .name(format!("helo-par-{wid}"))
                .spawn(move || worker_loop(pr, wid));
        }
        p
    })
}

fn worker_loop(p: &'static ParPool, wid: usize) {
    let mut seen = 0u64;
    let mut st = p.mtx.lock().unwrap_or_else(|e| e.into_inner());
    loop {
        while st.gen == seen {
            st = p.job_cv.wait(st).unwrap_or_else(|e| e.into_inner());
        }
        seen = st.gen;
        let (n, active, fn_ptr, tramp) = (st.n, st.active, st.fn_ptr, st.tramp);
        drop(st);
        if wid < active {
            let s = (wid * n) / active;
            let e = ((wid + 1) * n) / active;
            if s < e {
                IN_WORKER.with(|c| c.set(true));
                let _g = WorkerGuard;
                if let Some(tramp_fn) = tramp {
                    tramp_fn(fn_ptr, s, e);
                }
            }
            st = p.mtx.lock().unwrap_or_else(|e| e.into_inner());
            st.done += 1;
            if st.done == active {
                p.done_cv.notify_one();
            }
        } else {
            st = p.mtx.lock().unwrap_or_else(|e| e.into_inner());
        }
    }
}

fn call_tramp<F: Fn(usize, usize) + Sync>(ptr: usize, s: usize, e: usize) {
    let f = unsafe { &*(ptr as *const F) };
    f(s, e);
}

/// Runs `f(start, end)` partitioned across persistent worker threads for `[0, n)`.
pub fn par_for<F: Fn(usize, usize) + Sync>(n: usize, min_per_worker: usize, f: F) {
    if n == 0 {
        return;
    }
    let p = pool();
    let unit = min_per_worker.max(1);
    let active = p.nw.min(n.div_ceil(unit));
    if active <= 1 || IN_WORKER.with(|c| c.get()) {
        f(0, n);
        return;
    }
    let _submit = p.submit.lock().unwrap_or_else(|e| e.into_inner());
    let mut st = p.mtx.lock().unwrap_or_else(|e| e.into_inner());
    st.gen += 1;
    st.n = n;
    st.active = active;
    st.done = 0;
    st.fn_ptr = (&f as *const F) as usize;
    st.tramp = Some(call_tramp::<F>);
    p.job_cv.notify_all();
    while st.done < active {
        st = p.done_cv.wait(st).unwrap_or_else(|e| e.into_inner());
    }
}

/// Disjoint mutable pointer wrapper for `par_for` outputs.
#[derive(Clone, Copy)]
pub struct SyncMutPtr<T>(pub *mut T);
unsafe impl<T: Send> Sync for SyncMutPtr<T> {}
unsafe impl<T: Send> Send for SyncMutPtr<T> {}

impl<T> SyncMutPtr<T> {
    /// # Safety
    /// Caller guarantees `[off..off + len)` is within bounds and disjoint across workers.
    #[inline]
    pub unsafe fn slice_mut(self, off: usize, len: usize) -> &'static mut [T] {
        std::slice::from_raw_parts_mut(self.0.add(off), len)
    }

    /// # Safety
    /// Caller guarantees `idx` is within bounds and disjoint across workers.
    #[inline]
    pub unsafe fn write_at(self, idx: usize, val: T) {
        *self.0.add(idx) = val;
    }
}
