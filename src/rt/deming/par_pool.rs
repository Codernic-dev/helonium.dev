// SPDX-License-Identifier: Apache-2.0
//! Scoped parallel loop helper for Deming SIMD/BLAS workloads.

use crate::sys_limits::SystemBudget;
use std::cell::Cell;

thread_local! {
    static IN_WORKER: Cell<bool> = const { Cell::new(false) };
}

struct WorkerGuard;
impl Drop for WorkerGuard {
    fn drop(&mut self) {
        IN_WORKER.with(|c| c.set(false));
    }
}

/// Runs `f(start, end)` partitioned across worker threads for `[0, n)`.
pub fn par_for<F: Fn(usize, usize) + Sync>(n: usize, min_per_worker: usize, f: F) {
    if n == 0 {
        return;
    }
    let nw = SystemBudget::for_host().max_worker_threads.max(1);
    let unit = min_per_worker.max(1);
    let active = nw.min(n.div_ceil(unit));
    if active <= 1 || IN_WORKER.with(|c| c.get()) {
        f(0, n);
        return;
    }
    let f_ref = &f;
    std::thread::scope(|scope| {
        for wid in 1..active {
            let s = (wid * n) / active;
            let e = ((wid + 1) * n) / active;
            if s < e {
                scope.spawn(move || {
                    IN_WORKER.with(|c| c.set(true));
                    let _g = WorkerGuard;
                    f_ref(s, e);
                });
            }
        }
        let e0 = n / active;
        if e0 > 0 {
            IN_WORKER.with(|c| c.set(true));
            let _g = WorkerGuard;
            f_ref(0, e0);
        }
    });
}
