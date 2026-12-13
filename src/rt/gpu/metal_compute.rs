// SPDX-License-Identifier: Apache-2.0

#[cfg(target_os = "macos")]
extern "C" {
    fn helo_metal_available() -> i32;
    fn helo_metal_sgemm(a: *const f32, b: *const f32, c: *mut f32, m: u32, k: u32, n: u32) -> i32;
    fn helo_metal_ternary_matvec(w: *const u8, x: *const i8, out: *mut i32, rows: u32, cols: u32) -> i32;
    fn helo_metal_ternary_gemm(
        w: *const u8, x: *const i8, scales: *const f32, out: *mut f32,
        bsz: u32, rows: u32, cols: u32, gamma: f32,
    ) -> i32;
    fn helo_metal_adamw_f32(
        w: *mut f32, g: *const f32, mv: *mut f32, vv: *mut f32,
        rig: *const u8, rig_off: u32, rig_len: u32, n: u32,
        lr: f32, bc1: f32, bc2: f32, use_rig: i32,
    ) -> i32;
}

pub fn metal_compute_available() -> bool {
    #[cfg(target_os = "macos")]
    { unsafe { helo_metal_available() != 0 } }
    #[cfg(not(target_os = "macos"))]
    { false }
}

pub fn metal_dgemm_f64(a: &[f64], b: &[f64], out: &mut [f64], m: usize, k: usize, n: usize) -> bool {
    #[cfg(target_os = "macos")]
    {
        if !metal_compute_available() || m == 0 || k == 0 || n == 0 { return false; }
        let (mk, kn, mn) = (m * k, k * n, m * n);
        if a.len() < mk || b.len() < kn || out.len() < mn { return false; }
        let af: Vec<f32> = a[..mk].iter().map(|&v| v as f32).collect();
        let bf: Vec<f32> = b[..kn].iter().map(|&v| v as f32).collect();
        let mut cf = vec![0.0f32; mn];
        let ok = unsafe { helo_metal_sgemm(af.as_ptr(), bf.as_ptr(), cf.as_mut_ptr(), m as u32, k as u32, n as u32) != 0 };
        if ok { for i in 0..mn { out[i] = cf[i] as f64; } }
        ok
    }
    #[cfg(not(target_os = "macos"))]
    { let _ = (a, b, out, m, k, n); false }
}

pub fn metal_ternary_matvec(w: &[u8], x: &[i8], out: &mut [i32], rows: usize, cols: usize) -> bool {
    #[cfg(target_os = "macos")]
    {
        if rows.saturating_mul(cols) < 65_536 || !metal_compute_available() { return false; }
        let stride = (cols + 3) >> 2;
        if w.len() < rows.saturating_mul(stride) || x.len() < cols || out.len() < rows { return false; }
        unsafe { helo_metal_ternary_matvec(w.as_ptr(), x.as_ptr(), out.as_mut_ptr(), rows as u32, cols as u32) != 0 }
    }
    #[cfg(not(target_os = "macos"))]
    { let _ = (w, x, out, rows, cols); false }
}

pub fn metal_ternary_gemm(
    w: &[u8], x: &[i8], scales: &[f64], gamma: f64,
    bsz: usize, rows: usize, cols: usize, out: &mut [f64],
) -> bool {
    #[cfg(target_os = "macos")]
    {
        if bsz.saturating_mul(rows).saturating_mul(cols) < 4_000_000 || !metal_compute_available() { return false; }
        let stride = (cols + 3) >> 2;
        if w.len() < rows * stride || x.len() < bsz * cols || scales.len() < bsz || out.len() < bsz * rows { return false; }
        let sf: Vec<f32> = scales[..bsz].iter().map(|&v| v as f32).collect();
        let mut of = vec![0.0f32; bsz * rows];
        let ok = unsafe {
            helo_metal_ternary_gemm(w.as_ptr(), x.as_ptr(), sf.as_ptr(), of.as_mut_ptr(), bsz as u32, rows as u32, cols as u32, gamma as f32) != 0
        };
        if ok { for i in 0..(bsz * rows) { out[i] = of[i] as f64; } }
        ok
    }
    #[cfg(not(target_os = "macos"))]
    { let _ = (w, x, scales, gamma, bsz, rows, cols, out); false }
}

#[cfg(target_os = "macos")]
fn bits_to_f32(src: &[i64], n: usize) -> Vec<f32> {
    src[..n].iter().map(|&r| f64::from_bits(r as u64) as f32).collect()
}

pub fn metal_adamw_f64(
    w: &mut [i64], gr: &[i64], mv: &mut [i64], vv: &mut [i64],
    rig: Option<(&[u8], usize)>, lr: f64, bc1: f64, bc2: f64,
) -> bool {
    #[cfg(target_os = "macos")]
    {
        let n = w.len().min(gr.len()).min(mv.len()).min(vv.len());
        if n < 65_536 || !metal_compute_available() { return false; }
        let (mut wf, gf, mut mf, mut vf) = (bits_to_f32(w, n), bits_to_f32(gr, n), bits_to_f32(mv, n), bits_to_f32(vv, n));
        let (r_ptr, r_off, r_len, use_r) = match rig {
            Some((r, off)) if !r.is_empty() => (r.as_ptr(), off as u32, r.len() as u32, 1),
            Some((_, _)) => (std::ptr::null(), 0u32, 0u32, 1),
            None => (std::ptr::null(), 0u32, 0u32, 0),
        };
        let ok = unsafe {
            helo_metal_adamw_f32(
                wf.as_mut_ptr(), gf.as_ptr(), mf.as_mut_ptr(), vf.as_mut_ptr(),
                r_ptr, r_off, r_len, n as u32, lr as f32, bc1 as f32, bc2 as f32, use_r,
            ) != 0
        };
        if ok {
            for i in 0..n {
                w[i] = (wf[i] as f64).to_bits() as i64;
                mv[i] = (mf[i] as f64).to_bits() as i64;
                vv[i] = (vf[i] as f64).to_bits() as i64;
            }
        }
        ok
    }
    #[cfg(not(target_os = "macos"))]
    { let _ = (w, gr, mv, vv, rig, lr, bc1, bc2); false }
}

#[cfg(all(test, target_os = "macos"))]
mod tests {
    use super::*;
    use crate::rt::simd_par::ternary_matvec_slice_cpu;

    #[test]
    fn metal_kernels_match_cpu_parity() {
        assert!(metal_compute_available());
        let (m, k, n) = (64usize, 64usize, 64usize);
        let a: Vec<f64> = (0..m * k).map(|i| ((i % 7) as f64) * 0.25 - 0.5).collect();
        let b: Vec<f64> = (0..k * n).map(|i| ((i % 5) as f64) * 0.2 - 0.3).collect();
        let mut out_gpu = vec![0.0f64; m * n];
        assert!(metal_dgemm_f64(&a, &b, &mut out_gpu, m, k, n));
        for r in 0..m {
            for c in 0..n {
                let mut ref_v = 0.0;
                for p in 0..k { ref_v += a[r * k + p] * b[p * n + c]; }
                assert!((out_gpu[r * n + c] - ref_v).abs() < 1e-4);
            }
        }
        let (rows, cols) = (256usize, 256usize);
        let w = vec![0x64u8; rows * ((cols + 3) >> 2)];
        let x: Vec<i8> = (0..cols).map(|i| (i % 9) as i8 - 4).collect();
        let (mut og, mut oc) = (vec![0i32; rows], vec![0i32; rows]);
        assert!(metal_ternary_matvec(&w, &x, &mut og, rows, cols));
        ternary_matvec_slice_cpu(&w, &x, &mut oc, rows, cols, 0);
        assert_eq!(og, oc);

        let sz = 65_536usize;
        let mut wg: Vec<i64> = vec![0.5f64.to_bits() as i64; sz];
        let gr: Vec<i64> = vec![0.02f64.to_bits() as i64; sz];
        let (mut mg, mut vg) = (vec![0i64; sz], vec![0i64; sz]);
        let rig = vec![128u8; sz];
        assert!(metal_adamw_f64(&mut wg, &gr, &mut mg, &mut vg, Some((&rig, 0)), 1e-3, 0.1, 0.001));
        let w_upd = f64::from_bits(wg[0] as u64);
        assert!((w_upd - 0.5).abs() > 1e-5 && w_upd.is_finite());
        bench_gpu_vs_cpu();
    }

    fn bench_gpu_vs_cpu() {
        let (m, k, n) = (64usize, 512usize, 16384usize);
        let (a, b) = (vec![0.01f64; m * k], vec![0.02f64; k * n]);
        let mut out = vec![0.0f64; m * n];
        let _ = metal_dgemm_f64(&a, &b, &mut out, m, k, n);
        let t0 = std::time::Instant::now();
        for _ in 0..5 { assert!(metal_dgemm_f64(&a, &b, &mut out, m, k, n)); }
        let g_gemm = t0.elapsed().as_secs_f64();
        let t1 = std::time::Instant::now();
        for _ in 0..5 {
            extern "C" { fn cblas_dgemm(o: i32, ta: i32, tb: i32, m: i32, n: i32, k: i32, al: f64, a: *const f64, la: i32, b: *const f64, lb: i32, be: f64, c: *mut f64, lc: i32); }
            unsafe { cblas_dgemm(101, 111, 111, m as i32, n as i32, k as i32, 1.0, a.as_ptr(), k as i32, b.as_ptr(), n as i32, 0.0, out.as_mut_ptr(), n as i32); }
        }
        let c_gemm = t1.elapsed().as_secs_f64();
        let (rows, cols) = (2048usize, 512usize);
        let (w, x) = (vec![0x55u8; rows * ((cols + 3) >> 2)], vec![1i8; cols]);
        let mut mv = vec![0i32; rows];
        let t2 = std::time::Instant::now();
        for _ in 0..10 { assert!(metal_ternary_matvec(&w, &x, &mut mv, rows, cols)); }
        let g_tern = t2.elapsed().as_secs_f64();
        let t3 = std::time::Instant::now();
        for _ in 0..10 { ternary_matvec_slice_cpu(&w, &x, &mut mv, rows, cols, 0); }
        let c_tern = t3.elapsed().as_secs_f64();
        let (bb, rr, cc) = (192usize, 1024usize, 384usize);
        let (wb, xb, scb) = (vec![0x55u8; rr * ((cc + 3) >> 2)], vec![2i8; bb * cc], vec![0.1f64; bb]);
        let mut ogb = vec![0.0f64; bb * rr];
        let t4 = std::time::Instant::now();
        for _ in 0..5 { assert!(metal_ternary_gemm(&wb, &xb, &scb, 0.5, bb, rr, cc, &mut ogb)); }
        let g_tgem = t4.elapsed().as_secs_f64();
        eprintln!("BENCH_GEMM(5x): m={g_gemm:.4}s c={c_gemm:.4}s | TERN_MV(10x): m={g_tern:.4}s c={c_tern:.4}s | TERN_GEMM_192x1024x384(5x): metal={g_tgem:.4}s");
    }
}
