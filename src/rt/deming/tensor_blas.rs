// SPDX-License-Identifier: Apache-2.0

#[cfg(target_os = "macos")]
use super::par_chunks::par_chunks_mut;
#[cfg(target_os = "macos")]
use super::vec_math::with_f32_scratch3;
use super::vec_math::{par_f32_to_f64_into, par_f64_to_f32_vec};

#[cfg(target_os = "macos")]
#[link(name = "Accelerate", kind = "framework")]
extern "C" {
    fn cblas_dgemm(
        order: i32, trans_a: i32, trans_b: i32,
        m: i32, n: i32, k: i32, alpha: f64,
        a: *const f64, lda: i32, b: *const f64, ldb: i32,
        beta: f64, c: *mut f64, ldc: i32,
    );
    fn cblas_sgemm(
        order: i32, trans_a: i32, trans_b: i32,
        m: i32, n: i32, k: i32, alpha: f32,
        a: *const f32, lda: i32, b: *const f32, ldb: i32,
        beta: f32, c: *mut f32, ldc: i32,
    );
}

fn gemm_dims_valid(a_len: usize, b_len: usize, out_len: usize, m: usize, k: usize, n: usize) -> bool {
    if m == 0 || k == 0 || n == 0 { return false; }
    let Some(mk) = m.checked_mul(k) else { return false; };
    let Some(kn) = k.checked_mul(n) else { return false; };
    let Some(mn) = m.checked_mul(n) else { return false; };
    a_len >= mk && b_len >= kn && out_len >= mn
}

pub fn sgemm_f32(a: &[f32], b: &[f32], out: &mut [f32], m: usize, k: usize, n: usize, ta: bool, tb: bool) {
    if !gemm_dims_valid(a.len(), b.len(), out.len(), m, k, n) { return; }
    #[cfg(target_os = "macos")]
    if m > i32::MAX as usize || n > i32::MAX as usize || k > i32::MAX as usize { return; }
    #[cfg(target_os = "macos")]
    unsafe {
        let (op_a, lda) = if ta { (112, m as i32) } else { (111, k as i32) };
        let (op_b, ldb) = if tb { (112, k as i32) } else { (111, n as i32) };
        cblas_sgemm(101, op_a, op_b, m as i32, n as i32, k as i32, 1.0, a.as_ptr(), lda, b.as_ptr(), ldb, 0.0, out.as_mut_ptr(), n as i32);
        return;
    }
    #[cfg(not(target_os = "macos"))]
    {
        out[..m * n].fill(0.0);
        for i in 0..m {
            for p in 0..k {
                let av = if ta { a[p * m + i] } else { a[i * k + p] };
                for j in 0..n { out[i * n + j] += av * if tb { b[j * k + p] } else { b[p * n + j] }; }
            }
        }
    }
}

pub fn sgemm_accel_ta(a: &[f64], b: &[f64], out: &mut [f64], m: usize, k: usize, n: usize) {
    if !gemm_dims_valid(a.len(), b.len(), out.len(), m, k, n) { return; }
    if m.saturating_mul(k).saturating_mul(n) < 131_072 {
        dgemm_accel_ta(a, b, out, m, k, n);
        return;
    }
    let (af, bf) = (par_f64_to_f32_vec(&a[..m * k]), par_f64_to_f32_vec(&b[..k * n]));
    let mut cf = vec![0.0f32; m * n];
    if m.saturating_mul(k).saturating_mul(n) >= 32_000_000
        && crate::rt::gpu::metal_ops::metal_sgemm_ex(&af, &bf, &mut cf, m, k, n, true, false)
    {
        par_f32_to_f64_into(&cf, &mut out[..m * n]);
        return;
    }
    sgemm_f32(&af, &bf, &mut cf, m, k, n, true, false);
    par_f32_to_f64_into(&cf, &mut out[..m * n]);
}

fn dgemm_scalar(a: &[f64], b: &[f64], out: &mut [f64], m: usize, k: usize, n: usize) {
    out[..m * n].fill(0.0);
    for i in 0..m {
        for p in 0..k {
            let av = a[i * k + p];
            for j in 0..n { out[i * n + j] += av * b[p * n + j]; }
        }
    }
}

#[cfg(target_os = "macos")]
pub fn dgemm_accel(a: &[f64], b: &[f64], out: &mut [f64], m: usize, k: usize, n: usize) {
    if !gemm_dims_valid(a.len(), b.len(), out.len(), m, k, n) { return; }
    let ops = m.saturating_mul(k).saturating_mul(n);
    if ops < 4096 || m > i32::MAX as usize || n > i32::MAX as usize || k > i32::MAX as usize {
        dgemm_scalar(a, b, out, m, k, n);
        return;
    }
    if ops >= 131_072 {
        let (af, bf) = (par_f64_to_f32_vec(&a[..m * k]), par_f64_to_f32_vec(&b[..k * n]));
        let mut cf = vec![0.0f32; m * n];
        sgemm_f32(&af, &bf, &mut cf, m, k, n, false, false);
        par_f32_to_f64_into(&cf, &mut out[..m * n]);
        return;
    }
    unsafe {
        cblas_dgemm(
            101, 111, 111, m as i32, n as i32, k as i32, 1.0,
            a.as_ptr(), k as i32, b.as_ptr(), n as i32, 0.0, out.as_mut_ptr(), n as i32,
        );
    }
}

#[cfg(target_os = "macos")]
fn unpack_ternary_f32(wb: &[u8], wf: &mut [f32], r: usize, c: usize, st: usize) {
    let Some(total) = r.checked_mul(c) else { return; };
    if c == 0 || total > wf.len() { return; }
    par_chunks_mut(&mut wf[..total], c, 32, |r0, chunk| {
        for (dr, dst) in chunk.chunks_exact_mut(c).enumerate() {
            let row = r0 + dr;
            for (bi, &bv) in wb[row * st..(row + 1) * st].iter().enumerate() {
                for s in 0..4 {
                    if bi * 4 + s < c {
                        let code = (bv >> (s * 2)) & 3;
                        dst[bi * 4 + s] = if code == 1 { 1.0 } else if code == 2 { -1.0 } else { 0.0 };
                    }
                }
            }
        }
    });
}

#[cfg(target_os = "macos")]
pub fn ternary_gemm_amx(
    wb: &[u8], x_i8: &[i8], scales: &[f64], gamma: f64, b: usize, r: usize, c: usize,
) -> Option<Vec<i64>> {
    if b < 4 || b.saturating_mul(r).saturating_mul(c) < 65_536 || c > 65_536 { return None; }
    let st = (c + 3) >> 2;
    if wb.len() < r * st || x_i8.len() < b * c || scales.len() < b { return None; }
    let mut out_bits = vec![0i64; b * r];
    with_f32_scratch3(r * c, b * c, b * r, |wf, xf, of| {
        unpack_ternary_f32(wb, wf, r, c, st);
        par_chunks_mut(&mut xf[..b * c], 1, 32_768, |s, dst| {
            let end = s + dst.len();
            for (o, &v) in dst.iter_mut().zip(&x_i8[s..end]) { *o = v as f32; }
        });
        sgemm_f32(xf, wf, of, b, c, r, false, true);
        par_chunks_mut(&mut out_bits[..b * r], r, 32, |t0, chunk| {
            for (dt, dst) in chunk.chunks_exact_mut(r).enumerate() {
                let t = t0 + dt;
                let (mul, src) = (gamma * scales[t], &of[t * r..(t + 1) * r]);
                for (o, &v) in dst.iter_mut().zip(src) { *o = ((v as f64) * mul).to_bits() as i64; }
            }
        });
    });
    Some(out_bits)
}

#[cfg(target_os = "macos")]
pub fn dgemm_accel_ta(a: &[f64], b: &[f64], out: &mut [f64], m: usize, k: usize, n: usize) {
    if !gemm_dims_valid(a.len(), b.len(), out.len(), m, k, n) { return; }
    if m.saturating_mul(k).saturating_mul(n) < 4096 || m > i32::MAX as usize || n > i32::MAX as usize || k > i32::MAX as usize {
        out[..m * n].fill(0.0);
        for i in 0..m { for p in 0..k { let av = a[p * m + i]; for j in 0..n { out[i * n + j] += av * b[p * n + j]; } } }
        return;
    }
    unsafe {
        cblas_dgemm(
            101, 112, 111, m as i32, n as i32, k as i32, 1.0,
            a.as_ptr(), m as i32, b.as_ptr(), n as i32, 0.0, out.as_mut_ptr(), n as i32,
        );
    }
}

#[cfg(not(target_os = "macos"))]
pub fn dgemm_accel_ta(a: &[f64], b: &[f64], out: &mut [f64], m: usize, k: usize, n: usize) {
    if !gemm_dims_valid(a.len(), b.len(), out.len(), m, k, n) { return; }
    let mut at = vec![0.0f64; m * k];
    for p in 0..k { for i in 0..m { at[i * k + p] = a[p * m + i]; } }
    dgemm_accel(&at, b, out, m, k, n);
}

#[cfg(not(target_os = "macos"))]
pub fn dgemm_accel(a: &[f64], b: &[f64], out: &mut [f64], m: usize, k: usize, n: usize) {
    if !gemm_dims_valid(a.len(), b.len(), out.len(), m, k, n) { return; }
    let n_threads = std::thread::available_parallelism().map(|p| p.get()).unwrap_or(4).min(m.max(1));
    if m < 16 || m.saturating_mul(k).saturating_mul(n) < 65536 || n_threads <= 1 {
        dgemm_scalar(a, b, out, m, k, n);
        return;
    }
    let chunk = m.div_ceil(n_threads);
    std::thread::scope(|s| {
        for (tid, out_chunk) in out[..m * n].chunks_mut(chunk * n).enumerate() {
            let r0 = tid * chunk;
            let rows = out_chunk.len() / n;
            s.spawn(move || {
                dgemm_scalar(&a[r0 * k..(r0 + rows) * k], b, out_chunk, rows, k, n);
            });
        }
    });
}
