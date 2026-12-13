// SPDX-License-Identifier: Apache-2.0

use super::ffi::read_arg;
use std::sync::{Arc, Condvar, Mutex, OnceLock};

fn compute_row_range(w: &[u8], x: &[i8], out: &mut [i32], row_start: usize, cols: usize) {
    super::simd_fast::compute_row_range_fast(w, x, out, row_start, cols);
}

#[derive(Default)]
struct PoolJob {
    gen: u64,
    w_ptr: usize,
    w_len: usize,
    x_ptr: usize,
    x_len: usize,
    out_ptr: usize,
    rows: usize,
    cols: usize,
    workers: usize,
    remaining: usize,
}

struct SimdPool {
    pool_size: usize,
    submit_mtx: Mutex<()>,
    state: Arc<(Mutex<PoolJob>, Condvar, Condvar)>,
}

fn run_worker_chunk(job: &PoolJob, tid: usize) {
    let chunk = job.rows.div_ceil(job.workers);
    let start = (tid * chunk).min(job.rows);
    let end = (start + chunk).min(job.rows);
    if start >= end { return; }
    let w = unsafe { std::slice::from_raw_parts(job.w_ptr as *const u8, job.w_len) };
    let x = unsafe { std::slice::from_raw_parts(job.x_ptr as *const i8, job.x_len) };
    let out = unsafe { std::slice::from_raw_parts_mut((job.out_ptr as *mut i32).add(start), end - start) };
    compute_row_range(w, x, out, start, job.cols);
}

fn spawn_worker(tid: usize, state: Arc<(Mutex<PoolJob>, Condvar, Condvar)>) {
    let _ = std::thread::Builder::new().name(format!("helo-simd-{tid}")).spawn(move || {
        let mut seen = 0u64;
        loop {
            let (snap, cur_gen) = {
                let mut g = state.0.lock().unwrap_or_else(|e| e.into_inner());
                while g.gen == seen { g = state.1.wait(g).unwrap_or_else(|e| e.into_inner()); }
                let s = PoolJob { gen: g.gen, w_ptr: g.w_ptr, w_len: g.w_len, x_ptr: g.x_ptr, x_len: g.x_len,
                    out_ptr: g.out_ptr, rows: g.rows, cols: g.cols, workers: g.workers, remaining: 0 };
                (s, g.gen)
            };
            seen = cur_gen;
            if tid > 0 && tid < snap.workers {
                run_worker_chunk(&snap, tid);
                let mut g = state.0.lock().unwrap_or_else(|e| e.into_inner());
                g.remaining -= 1;
                if g.remaining == 0 { state.2.notify_all(); }
            }
        }
    });
}

fn global_pool() -> &'static SimdPool {
    static POOL: OnceLock<SimdPool> = OnceLock::new();
    POOL.get_or_init(|| {
        let n = crate::sys_limits::SystemBudget::for_host().max_worker_threads;
        let state = Arc::new((Mutex::new(PoolJob::default()), Condvar::new(), Condvar::new()));
        for tid in 1..n { spawn_worker(tid, Arc::clone(&state)); }
        SimdPool { pool_size: n, submit_mtx: Mutex::new(()), state }
    })
}

pub fn ternary_matvec_slice_cpu(w: &[u8], x: &[i8], out: &mut [i32], rows: usize, cols: usize, threads: usize) {
    let stride = (cols + 3) >> 2;
    if rows == 0 || cols == 0 || out.len() < rows || x.len() < cols || w.len() < rows * stride { return; }
    let pool = global_pool();
    let workers = if threads == 0 { pool.pool_size } else { threads }.clamp(1, pool.pool_size).min(rows);
    if workers <= 1 || rows < 16 || rows.saturating_mul(cols) < 524_288 {
        compute_row_range(w, x, &mut out[..rows], 0, cols);
        return;
    }
    let _submit = pool.submit_mtx.lock().unwrap_or_else(|e| e.into_inner());
    let snap = PoolJob { gen: 0, w_ptr: w.as_ptr() as usize, w_len: w.len(), x_ptr: x.as_ptr() as usize,
        x_len: x.len(), out_ptr: out.as_mut_ptr() as usize, rows, cols, workers, remaining: 0 };
    {
        let mut g = pool.state.0.lock().unwrap_or_else(|e| e.into_inner());
        *g = PoolJob { gen: g.gen + 1, remaining: workers - 1, ..snap };
        pool.state.1.notify_all();
    }
    run_worker_chunk(&snap, 0);
    let mut g = pool.state.0.lock().unwrap_or_else(|e| e.into_inner());
    while g.remaining > 0 { g = pool.state.2.wait(g).unwrap_or_else(|e| e.into_inner()); }
}

pub fn ternary_matvec_par_dispatch(args_ptr: usize, _rets_ptr: usize) -> u64 {
    let a = |i: usize| read_arg(args_ptr, i);
    let (w_ptr, w_len) = (a(0) as usize, a(1) as usize);
    let (x_ptr, x_len) = (a(2) as usize, a(3) as usize);
    let (o_ptr, o_len) = (a(4) as usize, a(5) as usize);
    let (rows, cols, threads) = (a(6) as i64, a(7) as i64, a(8) as i64);
    if w_ptr == 0 || x_ptr == 0 || o_ptr == 0 || rows <= 0 || cols <= 0 { return 0; }
    let (ru, cu) = (rows as usize, cols as usize);
    let stride = (cu + 3) >> 2;
    if o_len < ru || x_len < cu || w_len < ru.saturating_mul(stride) { return 0; }
    let w = unsafe { std::slice::from_raw_parts(w_ptr as *const u8, w_len) };
    let x = unsafe { std::slice::from_raw_parts(x_ptr as *const i8, x_len) };
    let out = unsafe { std::slice::from_raw_parts_mut(o_ptr as *mut i32, o_len) };
    ternary_matvec_slice_cpu(w, x, out, ru, cu, threads.max(0) as usize);
    0
}
