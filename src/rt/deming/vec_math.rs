// SPDX-License-Identifier: Apache-2.0

use super::par_pool::{par_for, SyncMutPtr};
use std::cell::RefCell;

#[cfg(target_os = "macos")]
#[link(name = "Accelerate", kind = "framework")]
extern "C" {
    fn vvexpf(z: *mut f32, x: *const f32, n: *const i32);
    fn vvexp(z: *mut f64, x: *const f64, n: *const i32);
}

pub struct F32Scratch3 {
    pub a: Vec<f32>,
    pub b: Vec<f32>,
    pub c: Vec<f32>,
}

thread_local! {
    static TLS_SCRATCH: RefCell<F32Scratch3> = const { RefCell::new(F32Scratch3 {
        a: Vec::new(), b: Vec::new(), c: Vec::new(),
    }) };
}

pub fn with_f32_scratch3<R>(na: usize, nb: usize, nc: usize, f: impl FnOnce(&mut [f32], &mut [f32], &mut [f32]) -> R) -> R {
    TLS_SCRATCH.with(|cell| {
        let mut s = cell.borrow_mut();
        if s.a.len() < na { s.a.resize(na, 0.0); }
        if s.b.len() < nb { s.b.resize(nb, 0.0); }
        if s.c.len() < nc { s.c.resize(nc, 0.0); }
        let F32Scratch3 { a, b, c } = &mut *s;
        f(&mut a[..na], &mut b[..nb], &mut c[..nc])
    })
}

pub fn expf_inplace(vals: &mut [f32]) {
    if vals.is_empty() { return; }
    #[cfg(target_os = "macos")]
    unsafe {
        let n = vals.len() as i32;
        vvexpf(vals.as_mut_ptr(), vals.as_ptr(), &n);
        return;
    }
    #[cfg(not(target_os = "macos"))]
    for x in vals.iter_mut() { *x = x.exp(); }
}

pub fn exp_f64_inplace(vals: &mut [f64]) {
    if vals.is_empty() { return; }
    #[cfg(target_os = "macos")]
    unsafe {
        let n = vals.len() as i32;
        vvexp(vals.as_mut_ptr(), vals.as_ptr(), &n);
        return;
    }
    #[cfg(not(target_os = "macos"))]
    for x in vals.iter_mut() { *x = x.exp(); }
}

pub fn par_f64_to_f32_into(src: &[f64], dst: &mut [f32]) {
    let n = src.len().min(dst.len());
    let dp = SyncMutPtr(dst.as_mut_ptr());
    par_for(n, 32_768, |s, e| {
        let out = unsafe { dp.slice_mut(s, e - s) };
        for (o, &v) in out.iter_mut().zip(&src[s..e]) { *o = v as f32; }
    });
}

pub fn par_f64_to_f32_vec(src: &[f64]) -> Vec<f32> {
    let mut dst = vec![0.0f32; src.len()];
    par_f64_to_f32_into(src, &mut dst);
    dst
}

pub fn par_f32_to_f64_into(src: &[f32], dst: &mut [f64]) {
    let n = src.len().min(dst.len());
    let dp = SyncMutPtr(dst.as_mut_ptr());
    par_for(n, 32_768, |s, e| {
        let out = unsafe { dp.slice_mut(s, e - s) };
        for (o, &v) in out.iter_mut().zip(&src[s..e]) { *o = v as f64; }
    });
}

pub fn par_bits_to_f32_fill(src: &[i64], dst: &mut [f32]) {
    let n = src.len().min(dst.len());
    let dp = SyncMutPtr(dst.as_mut_ptr());
    par_for(n, 32_768, |s, e| {
        let out = unsafe { dp.slice_mut(s, e - s) };
        for (o, &raw) in out.iter_mut().zip(&src[s..e]) { *o = f64::from_bits(raw as u64) as f32; }
    });
    if n < dst.len() { dst[n..].fill(0.0); }
}

pub fn par_f32_add_to_bits(src: &[f32], dst_bits: &mut [i64]) {
    let n = src.len().min(dst_bits.len());
    let dp = SyncMutPtr(dst_bits.as_mut_ptr());
    par_for(n, 32_768, |s, e| {
        let out = unsafe { dp.slice_mut(s, e - s) };
        for (o, &v) in out.iter_mut().zip(&src[s..e]) {
            *o = (f64::from_bits(*o as u64) + v as f64).to_bits() as i64;
        }
    });
}

pub fn accum_dw_f64_fallback(dy: &[i64], x: &[i64], s: usize, od: usize, id: usize) -> Vec<f64> {
    let dyf: Vec<f64> = (0..s * od).map(|i| dy.get(i).map(|&v| f64::from_bits(v as u64)).unwrap_or(0.0)).collect();
    let xf: Vec<f64> = (0..s * id).map(|i| x.get(i).map(|&v| f64::from_bits(v as u64)).unwrap_or(0.0)).collect();
    let mut dt = vec![0.0f64; od * id];
    super::tensor_blas::dgemm_accel_ta(&dyf, &xf, &mut dt, od, s, id);
    dt
}
