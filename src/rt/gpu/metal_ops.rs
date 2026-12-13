// SPDX-License-Identifier: Apache-2.0

#[cfg(target_os = "macos")]
use super::metal_compute::metal_compute_available;
use crate::rt::deming::par_pool::{par_for, SyncMutPtr};

#[cfg(target_os = "macos")]
extern "C" {
    fn helo_metal_sgemm_ex(
        a: *const f32, b: *const f32, c: *mut f32,
        m: u32, k: u32, n: u32, trans_a: i32, trans_b: i32,
    ) -> i32;
    fn helo_metal_retrain_adamw_f32(
        w: *mut f32, anc: *const f32, g: *const f32, mv: *mut f32, vv: *mut f32,
        rig: *const u8, rig_off: u32, rig_len: u32, n: u32, lr: f32, bc1: f32, bc2: f32,
    ) -> i32;
}

pub fn gpu_disabled() -> bool {
    std::env::var_os("HELO_GPU_OFF").is_some_and(|v| v == "1")
}

pub fn par_bits_to_f32(src: &[i64], n: usize) -> Vec<f32> {
    let mut dst = vec![0.0f32; n];
    let dp = SyncMutPtr(dst.as_mut_ptr());
    par_for(n, 16_384, |s, e| {
        let out = unsafe { dp.slice_mut(s, e - s) };
        for (o, &r) in out.iter_mut().zip(&src[s..e]) { *o = f64::from_bits(r as u64) as f32; }
    });
    dst
}

pub fn par_f32_to_bits(src: &[f32], dst: &mut [i64]) {
    let n = src.len().min(dst.len());
    let dp = SyncMutPtr(dst.as_mut_ptr());
    par_for(n, 16_384, |s, e| {
        let out = unsafe { dp.slice_mut(s, e - s) };
        for (o, &v) in out.iter_mut().zip(&src[s..e]) { *o = (v as f64).to_bits() as i64; }
    });
}

pub fn metal_sgemm_ex(
    a: &[f32], b: &[f32], c: &mut [f32], m: usize, k: usize, n: usize, ta: bool, tb: bool,
) -> bool {
    #[cfg(target_os = "macos")]
    {
        if gpu_disabled() || !metal_compute_available() || m == 0 || k == 0 || n == 0 { return false; }
        unsafe {
            helo_metal_sgemm_ex(
                a.as_ptr(), b.as_ptr(), c.as_mut_ptr(),
                m as u32, k as u32, n as u32, i32::from(ta), i32::from(tb),
            ) != 0
        }
    }
    #[cfg(not(target_os = "macos"))]
    { let _ = (a, b, c, m, k, n, ta, tb); false }
}

pub fn metal_retrain_adamw_f64(
    w: &mut [i64], anc: &[i64], gr: &[i64], mv: &mut [i64], vv: &mut [i64],
    rig: (&[u8], usize), lr: f64, bc1: f64, bc2: f64,
) -> bool {
    #[cfg(target_os = "macos")]
    {
        let n = w.len().min(anc.len()).min(gr.len()).min(mv.len()).min(vv.len());
        if n < 262_144 || gpu_disabled() || !metal_compute_available() { return false; }
        let (mut wf, af, gf) = (par_bits_to_f32(w, n), par_bits_to_f32(anc, n), par_bits_to_f32(gr, n));
        let (mut mf, mut vf) = (par_bits_to_f32(mv, n), par_bits_to_f32(vv, n));
        let (r_ptr, r_len) = if rig.0.is_empty() { (std::ptr::null(), 0u32) } else { (rig.0.as_ptr(), rig.0.len() as u32) };
        let ok = unsafe {
            helo_metal_retrain_adamw_f32(
                wf.as_mut_ptr(), af.as_ptr(), gf.as_ptr(), mf.as_mut_ptr(), vf.as_mut_ptr(),
                r_ptr, rig.1 as u32, r_len, n as u32, lr as f32, bc1 as f32, bc2 as f32,
            ) != 0
        };
        if ok {
            par_f32_to_bits(&wf, w);
            par_f32_to_bits(&mf, mv);
            par_f32_to_bits(&vf, vv);
        }
        ok
    }
    #[cfg(not(target_os = "macos"))]
    { let _ = (w, anc, gr, mv, vv, rig, lr, bc1, bc2); false }
}

#[cfg(all(test, target_os = "macos"))]
mod tests {
    use super::*;

    #[test]
    fn metal_sgemm_ex_and_retrain_adamw_parity() {
        assert!(metal_compute_available());
        let (m, k, n) = (32usize, 64usize, 48usize);
        let a: Vec<f32> = (0..k * m).map(|i| ((i % 7) as f32) * 0.2 - 0.5).collect();
        let b: Vec<f32> = (0..k * n).map(|i| ((i % 5) as f32) * 0.3 - 0.4).collect();
        let mut c = vec![0.0f32; m * n];
        assert!(metal_sgemm_ex(&a, &b, &mut c, m, k, n, true, false));
        for r in 0..m {
            for col in 0..n {
                let mut rf = 0.0f32;
                for p in 0..k { rf += a[p * m + r] * b[p * n + col]; }
                assert!((c[r * n + col] - rf).abs() < 1e-4);
            }
        }
        let sz = 262_144usize;
        let mut w = vec![0.5f64.to_bits() as i64; sz];
        let anc = vec![0.25f64.to_bits() as i64; sz];
        let gr = vec![0.02f64.to_bits() as i64; sz];
        let (mut mv, mut vv) = (vec![0i64; sz], vec![0i64; sz]);
        let rig = vec![128u8; sz];
        assert!(metal_retrain_adamw_f64(&mut w, &anc, &gr, &mut mv, &mut vv, (&rig, 0), 1e-3, 0.1, 0.001));
        assert!((f64::from_bits(w[0] as u64) - 0.5).abs() > 1e-5);
    }
}
