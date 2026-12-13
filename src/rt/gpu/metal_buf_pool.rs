// SPDX-License-Identifier: Apache-2.0

#[cfg(target_os = "macos")]
use super::metal_ops::gpu_disabled;
#[cfg(target_os = "macos")]
use crate::rt::deming::par_pool::{par_for, SyncMutPtr};

#[cfg(target_os = "macos")]
extern "C" {
    fn helo_metal_pool_ready() -> i32;
    fn helo_metal_buf_alloc(bytes: usize) -> u32;
    fn helo_metal_buf_free(h: u32);
    fn helo_metal_buf_ptr(h: u32, out_bytes: *mut usize) -> *mut u8;
    fn helo_metal_graph_begin() -> i32;
    fn helo_metal_graph_commit_wait() -> i32;
    fn helo_metal_mps_sgemm_buf(
        ha: u32, off_a: usize, hb: u32, off_b: usize, hc: u32, off_c: usize,
        m: u32, k: u32, n: u32, ta: i32, tb: i32, alpha: f32, beta: f32,
    ) -> i32;
}

pub fn pool_available() -> bool {
    #[cfg(target_os = "macos")]
    { !gpu_disabled() && unsafe { helo_metal_pool_ready() != 0 } }
    #[cfg(not(target_os = "macos"))]
    { false }
}

pub fn buf_alloc(bytes: usize) -> Option<u32> {
    #[cfg(target_os = "macos")]
    {
        if !pool_available() { return None; }
        let h = unsafe { helo_metal_buf_alloc(bytes) };
        if h != 0 { Some(h) } else { None }
    }
    #[cfg(not(target_os = "macos"))]
    { let _ = bytes; None }
}

pub fn buf_alloc_f32(elems: usize) -> Option<u32> {
    buf_alloc(elems.saturating_mul(std::mem::size_of::<f32>()))
}

pub fn buf_free(h: u32) {
    #[cfg(target_os = "macos")]
    if h != 0 { unsafe { helo_metal_buf_free(h); } }
    #[cfg(not(target_os = "macos"))]
    { let _ = h; }
}

pub fn upload_f64_bits_to_f32(h: u32, src_bits: &[i64], off_elems: usize) -> bool {
    #[cfg(target_os = "macos")]
    {
        let mut blen = 0usize;
        let raw = unsafe { helo_metal_buf_ptr(h, &mut blen) };
        let cap = blen / 4;
        if raw.is_null() || off_elems + src_bits.len() > cap { return false; }
        let dst_p = unsafe { (raw as *mut f32).add(off_elems) };
        let sp = SyncMutPtr(dst_p);
        par_for(src_bits.len(), 16_384, |s, e| {
            let sl = unsafe { sp.slice_mut(s, e - s) };
            for (o, &b) in sl.iter_mut().zip(&src_bits[s..e]) { *o = f64::from_bits(b as u64) as f32; }
        });
        true
    }
    #[cfg(not(target_os = "macos"))]
    { let _ = (h, src_bits, off_elems); false }
}

pub fn download_f32_to_f64_bits(h: u32, dst_bits: &mut [i64], off_elems: usize) -> bool {
    #[cfg(target_os = "macos")]
    {
        let mut blen = 0usize;
        let raw = unsafe { helo_metal_buf_ptr(h, &mut blen) };
        let cap = blen / 4;
        if raw.is_null() || off_elems + dst_bits.len() > cap { return false; }
        let src = unsafe { std::slice::from_raw_parts((raw as *const f32).add(off_elems), dst_bits.len()) };
        let dp = SyncMutPtr(dst_bits.as_mut_ptr());
        par_for(dst_bits.len(), 16_384, |s, e| {
            let sl = unsafe { dp.slice_mut(s, e - s) };
            for (o, &v) in sl.iter_mut().zip(&src[s..e]) { *o = (v as f64).to_bits() as i64; }
        });
        true
    }
    #[cfg(not(target_os = "macos"))]
    { let _ = (h, dst_bits, off_elems); false }
}

pub fn upload_bytes(h: u32, src: &[u8]) -> bool {
    #[cfg(target_os = "macos")]
    {
        let mut blen = 0usize;
        let raw = unsafe { helo_metal_buf_ptr(h, &mut blen) };
        if raw.is_null() || src.len() > blen { return false; }
        unsafe { std::ptr::copy_nonoverlapping(src.as_ptr(), raw, src.len()); }
        true
    }
    #[cfg(not(target_os = "macos"))]
    { let _ = (h, src); false }
}

pub fn upload_i32_slice(h: u32, src: &[i32]) -> bool {
    let bytes = unsafe { std::slice::from_raw_parts(src.as_ptr() as *const u8, src.len() * 4) };
    upload_bytes(h, bytes)
}

pub fn download_f32_slice(h: u32, dst: &mut [f32]) -> bool {
    #[cfg(target_os = "macos")]
    {
        let mut blen = 0usize;
        let raw = unsafe { helo_metal_buf_ptr(h, &mut blen) };
        if raw.is_null() || dst.len() * 4 > blen { return false; }
        unsafe { std::ptr::copy_nonoverlapping(raw as *const f32, dst.as_mut_ptr(), dst.len()); }
        true
    }
    #[cfg(not(target_os = "macos"))]
    { let _ = (h, dst); false }
}

pub fn read_f32_scalar(h: u32, idx: usize) -> f32 {
    #[cfg(target_os = "macos")]
    {
        let mut blen = 0usize;
        let raw = unsafe { helo_metal_buf_ptr(h, &mut blen) };
        if raw.is_null() || (idx + 1) * 4 > blen { return 0.0; }
        unsafe { *(raw as *const f32).add(idx) }
    }
    #[cfg(not(target_os = "macos"))]
    { let _ = (h, idx); 0.0 }
}

pub fn graph_begin() -> bool {
    #[cfg(target_os = "macos")]
    { pool_available() && unsafe { helo_metal_graph_begin() != 0 } }
    #[cfg(not(target_os = "macos"))]
    { false }
}

pub fn graph_commit_wait() -> bool {
    #[cfg(target_os = "macos")]
    { unsafe { helo_metal_graph_commit_wait() != 0 } }
    #[cfg(not(target_os = "macos"))]
    { false }
}

pub fn mps_sgemm_buf(
    ha: u32, off_a: usize, hb: u32, off_b: usize, hc: u32, off_c: usize,
    m: usize, k: usize, n: usize, ta: bool, tb: bool, alpha: f32, beta: f32,
) -> bool {
    #[cfg(target_os = "macos")]
    unsafe {
        helo_metal_mps_sgemm_buf(
            ha, off_a * 4, hb, off_b * 4, hc, off_c * 4,
            m as u32, k as u32, n as u32, i32::from(ta), i32::from(tb), alpha, beta,
        ) != 0
    }
    #[cfg(not(target_os = "macos"))]
    { let _ = (ha, off_a, hb, off_b, hc, off_c, m, k, n, ta, tb, alpha, beta); false }
}

#[cfg(all(test, target_os = "macos"))]
mod tests {
    use super::*;

    #[test]
    fn metal_pool_and_mps_buf_parity() {
        assert!(pool_available());
        let ha = buf_alloc_f32(16).unwrap();
        let hb = buf_alloc_f32(16).unwrap();
        let hc = buf_alloc_f32(16).unwrap();
        let a: Vec<i64> = (0..16).map(|i| ((i % 5) as f64).to_bits() as i64).collect();
        let b: Vec<i64> = (0..16).map(|i| (((i + 1) % 3) as f64).to_bits() as i64).collect();
        assert!(upload_f64_bits_to_f32(ha, &a, 0));
        assert!(upload_f64_bits_to_f32(hb, &b, 0));
        assert!(graph_begin());
        assert!(mps_sgemm_buf(ha, 0, hb, 0, hc, 0, 4, 4, 4, false, false, 1.0, 0.0));
        assert!(graph_commit_wait());
        let mut out = vec![0i64; 16];
        assert!(download_f32_to_f64_bits(hc, &mut out, 0));
        for r in 0..4 {
            for c in 0..4 {
                let mut ref_v = 0.0;
                for k in 0..4 {
                    ref_v += f64::from_bits(a[r * 4 + k] as u64) * f64::from_bits(b[k * 4 + c] as u64);
                }
                assert!((f64::from_bits(out[r * 4 + c] as u64) - ref_v).abs() < 1e-4);
            }
        }
        buf_free(ha); buf_free(hb); buf_free(hc);
    }
}