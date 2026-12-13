// SPDX-License-Identifier: Apache-2.0

#[cfg(target_os = "macos")]
extern "C" {
    pub fn helo_metal_nn_rmsnorm_fwd(hx: u32, hg: u32, ho: u32, hi: u32, seq: u32, dim: u32, goff: u32) -> i32;
    pub fn helo_metal_nn_rmsnorm_bwd(hx: u32, hg: u32, hi: u32, hdy: u32, hdx: u32, hdg: u32, seq: u32, dim: u32, goff: u32) -> i32;
    pub fn helo_metal_nn_swiglu_fwd(hg: u32, hu: u32, ho: u32, n: u32) -> i32;
    pub fn helo_metal_nn_swiglu_bwd(hg: u32, hu: u32, hda: u32, hdg: u32, hdu: u32, n: u32) -> i32;
    pub fn helo_metal_nn_rope(hbuf: u32, ws: u32, nh: u32, hd: u32, bsz: u32, inv: i32) -> i32;
    pub fn helo_metal_nn_axpy_ab(hsrc: u32, hdst: u32, n: u32, a: f32, b: f32) -> i32;
    pub fn helo_metal_nn_embed(hemb: u32, htok: u32, hout: u32, seq: u32, dim: u32, is_bwd: i32, pad_zero: u32) -> i32;
    pub fn helo_metal_nn_quant_ternary(hw: u32, hwq: u32, off: u32, n: u32, gm: f32) -> i32;
    pub fn helo_metal_nn_quant_act_i8(hx: u32, seq: u32, dim: u32) -> i32;
    pub fn helo_metal_nn_copy_quant_act_i8(hsrc: u32, hdst: u32, seq: u32, dim: u32) -> i32;
    pub fn helo_metal_mha_fwd(hq: u32, hk: u32, hv: u32, hout: u32, hpb: u32, bsz: u32, ws: u32, nh: u32, hd: u32) -> i32;
    pub fn helo_metal_mha_bwd(hq: u32, hk: u32, hv: u32, hpb: u32, hdo: u32, hdq: u32, hdk: u32, hdv: u32, hds: u32, bsz: u32, ws: u32, nh: u32, hd: u32) -> i32;
    pub fn helo_metal_vocab_ptr_loss(hzv: u32, hgt: u32, hy: u32, hpc: u32, hdz: u32, hmeta: u32, nm: u32, vocab: u32, inv_sd: f32, g_scale: f32) -> i32;
    pub fn helo_metal_adamw_pure(hw: u32, hg: u32, hm: u32, hv: u32, off_w: u32, off_g: u32, n: u32, lr: f32, bc1: f32, bc2: f32) -> i32;
    pub fn helo_metal_cap_rms(hw: u32, off: u32, n: u32, cap: f32) -> i32;
    pub fn helo_metal_opt_quant_w(hw: u32, hwq: u32, htmp: u32, hgm: u32, off: u32, n: u32) -> i32;
    pub fn helo_metal_opt_sum_sq_acc(hv: u32, htmp: u32, hacc: u32, off: u32, n: u32, acc_idx: u32) -> i32;
    pub fn helo_metal_opt_zero(hdst: u32, n: u32) -> i32;
    pub fn helo_metal_opt_copy_slice(hsrc: u32, hdst: u32, off: u32, n: u32) -> i32;
    pub fn helo_metal_opt_copy_to_off(hsrc: u32, hdst: u32, off: u32, n: u32) -> i32;
    pub fn helo_metal_opt_cap_rms_fast(hw: u32, htmp: u32, hgm: u32, off: u32, n: u32, cap: f32) -> i32;
    pub fn helo_metal_opt_quant_batch(hw: u32, hwq: u32, htbl: u32, n_slices: u32) -> i32;
    pub fn helo_metal_opt_sum_sq_batch(hgw: u32, hgn: u32, htbl: u32, hacc: u32, n_slices: u32) -> i32;
    pub fn helo_metal_opt_cap_batch(hw: u32, hn: u32, htbl: u32, n_slices: u32) -> i32;
}

#[cfg(all(test, target_os = "macos"))]
mod tests {
    use super::*;
    use crate::rt::gpu::metal_buf_pool::{buf_alloc_f32, buf_free, download_f32_to_f64_bits, graph_begin, graph_commit_wait, pool_available, upload_f64_bits_to_f32};

    fn mk_bits(v: &[f64]) -> Vec<i64> { v.iter().map(|x| x.to_bits() as i64).collect() }

    #[test]
    fn metal_nn_and_attn_parity() {
        assert!(pool_available());
        let (bsz, ws, nh, hd) = (2u32, 8u32, 2u32, 16u32);
        let dim = nh * hd;
        let tot = (bsz * ws * dim) as usize;
        let x: Vec<f64> = (0..tot).map(|i| ((i % 13) as f64 - 6.0) * 0.1).collect();
        let g: Vec<f64> = (0..dim as usize).map(|i| 0.8 + (i % 5) as f64 * 0.1).collect();
        let (hx, hg, ho, hi) = (buf_alloc_f32(tot).unwrap(), buf_alloc_f32(dim as usize).unwrap(), buf_alloc_f32(tot).unwrap(), buf_alloc_f32((bsz * ws) as usize).unwrap());
        assert!(upload_f64_bits_to_f32(hx, &mk_bits(&x), 0));
        assert!(upload_f64_bits_to_f32(hg, &mk_bits(&g), 0));
        assert!(graph_begin());
        unsafe { assert_eq!(helo_metal_nn_rmsnorm_fwd(hx, hg, ho, hi, bsz * ws, dim, 0), 1); }
        assert!(graph_commit_wait());
        let mut out_b = vec![0i64; tot];
        assert!(download_f32_to_f64_bits(ho, &mut out_b, 0));
        for t in 0..(bsz * ws) as usize {
            let ss: f64 = (0..dim as usize).map(|k| x[t * dim as usize + k].powi(2)).sum();
            let iv = 1.0 / (ss / dim as f64 + 1e-6).sqrt();
            for k in 0..dim as usize {
                let want = x[t * dim as usize + k] * iv * g[k];
                assert!((f64::from_bits(out_b[t * dim as usize + k] as u64) - want).abs() < 1e-4);
            }
        }
        let pb_len = (bsz * nh * ws * ws) as usize;
        let (hq, hk, hv, hpb) = (buf_alloc_f32(tot).unwrap(), buf_alloc_f32(tot).unwrap(), buf_alloc_f32(tot).unwrap(), buf_alloc_f32(pb_len).unwrap());
        assert!(upload_f64_bits_to_f32(hq, &mk_bits(&x), 0));
        assert!(upload_f64_bits_to_f32(hk, &mk_bits(&x), 0));
        assert!(upload_f64_bits_to_f32(hv, &mk_bits(&x), 0));
        assert!(graph_begin());
        unsafe {
            assert_eq!(helo_metal_nn_rope(hq, ws, nh, hd, bsz, 0), 1);
            assert_eq!(helo_metal_nn_rope(hk, ws, nh, hd, bsz, 0), 1);
            assert_eq!(helo_metal_mha_fwd(hq, hk, hv, ho, hpb, bsz, ws, nh, hd), 1);
        }
        assert!(graph_commit_wait());
        assert!(download_f32_to_f64_bits(ho, &mut out_b, 0));
        assert!(out_b.iter().any(|&v| f64::from_bits(v as u64).abs() > 1e-3));
        for h in [hx, hg, ho, hi, hq, hk, hv, hpb] { buf_free(h); }
    }
}
