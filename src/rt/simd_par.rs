// SPDX-License-Identifier: Apache-2.0

use super::ffi::read_arg;

fn compute_row_range(w: &[u8], x: &[i8], out: &mut [i32], row_start: usize, cols: usize) {
    super::simd_fast::compute_row_range_fast(w, x, out, row_start, cols);
}

pub fn ternary_matvec_slice_cpu(
    w: &[u8],
    x: &[i8],
    out: &mut [i32],
    rows: usize,
    cols: usize,
    threads: usize,
) {
    let stride = (cols + 3) >> 2;
    if rows == 0 || cols == 0 || out.len() < rows || x.len() < cols || w.len() < rows * stride {
        return;
    }
    let max_workers = crate::sys_limits::SystemBudget::for_host()
        .max_worker_threads
        .max(1);
    let workers = if threads == 0 { max_workers } else { threads }
        .clamp(1, max_workers)
        .min(rows);
    if workers <= 1 || rows < 16 || rows.saturating_mul(cols) < 524_288 {
        compute_row_range(w, x, &mut out[..rows], 0, cols);
        return;
    }
    let chunk = rows.div_ceil(workers);
    let (first, rest) = out[..rows].split_at_mut(chunk.min(rows));
    std::thread::scope(|scope| {
        for (idx, out_chunk) in rest.chunks_mut(chunk).enumerate() {
            let start = (idx + 1) * chunk;
            scope.spawn(move || compute_row_range(w, x, out_chunk, start, cols));
        }
        compute_row_range(w, x, first, 0, cols);
    });
}

fn ranges_disjoint(a: usize, a_bytes: usize, b: usize, b_bytes: usize) -> bool {
    let (Some(a_end), Some(b_end)) = (a.checked_add(a_bytes), b.checked_add(b_bytes)) else {
        return false;
    };
    a_end <= b || b_end <= a
}

pub fn ternary_matvec_par_dispatch(args_ptr: usize, _rets_ptr: usize) -> u64 {
    let a = |i: usize| read_arg(args_ptr, i);
    let (w_ptr, w_len) = (a(0) as usize, a(1) as usize);
    let (x_ptr, x_len) = (a(2) as usize, a(3) as usize);
    let (o_ptr, o_len) = (a(4) as usize, a(5) as usize);
    let (rows, cols, threads) = (a(6) as i64, a(7) as i64, a(8) as i64);
    if w_ptr == 0 || x_ptr == 0 || o_ptr == 0 || rows <= 0 || cols <= 0 { return 0; }
    let (ru, cu) = (rows as usize, cols as usize);
    let stride = cu.div_ceil(4);
    let Some(min_w) = ru.checked_mul(stride) else { return 0; };
    let Some(o_bytes) = o_len.checked_mul(std::mem::size_of::<i32>()) else { return 0; };
    let max_bytes = isize::MAX as usize;
    if o_len < ru
        || x_len < cu
        || w_len < min_w
        || w_len > max_bytes
        || x_len > max_bytes
        || o_bytes > max_bytes
        || !o_ptr.is_multiple_of(std::mem::align_of::<i32>())
        || !ranges_disjoint(o_ptr, o_bytes, w_ptr, w_len)
        || !ranges_disjoint(o_ptr, o_bytes, x_ptr, x_len)
    {
        return 0;
    }
    let w = unsafe { std::slice::from_raw_parts(w_ptr as *const u8, w_len) };
    let x = unsafe { std::slice::from_raw_parts(x_ptr as *const i8, x_len) };
    let out = unsafe { std::slice::from_raw_parts_mut(o_ptr as *mut i32, o_len) };
    ternary_matvec_slice_cpu(w, x, out, ru, cu, threads.max(0) as usize);
    0
}
