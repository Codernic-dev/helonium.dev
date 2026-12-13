// SPDX-License-Identifier: Apache-2.0

#[cfg(target_os = "macos")]
use super::metal_bitnet_ops::{encode_layer_bwd, encode_layer_fwd, encode_opt_cap_and_norms, encode_quant_all_layers};
#[cfg(target_os = "macos")]
use super::metal_bitnet_state::GpuBitNetSession;
use super::metal_bitnet_state::with_session;
#[cfg(target_os = "macos")]
use super::metal_buf_pool::{graph_begin, graph_commit_wait, read_f32_scalar};
use super::metal_buf_pool::{download_f32_to_f64_bits, upload_f64_bits_to_f32};
#[cfg(target_os = "macos")]
use super::metal_nn_ops::*;

#[cfg(target_os = "macos")]
pub fn gpu_bitnet_fwd_h(sess_id: u64, h_in_bits: &[i64], seq: i64, wseq: i64, ste: i64) -> Option<Vec<i64>> {
    let sd = (seq as usize) * with_session(sess_id, |s| s.cfg.dm as usize)?;
    if seq <= 0 || h_in_bits.len() < sd { return None; }
    with_session(sess_id, |s| {
        if !s.ensure_scratch(seq as u32, wseq as u32, seq <= 2048) { return None; }
        if !upload_f64_bits_to_f32(s.h_in, &h_in_bits[..sd], 0) { return None; }
        if !graph_begin() { return None; }
        let ok = run_fwd_graph(s, seq as u32, wseq.max(1) as u32, ste);
        if !graph_commit_wait() || !ok { return None; }
        let mut out = vec![0i64; sd];
        if !download_f32_to_f64_bits(s.h_hf, &mut out, 0) { return None; }
        Some(out)
    })?
}

#[cfg(not(target_os = "macos"))]
pub fn gpu_bitnet_fwd_h(_: u64, _: &[i64], _: i64, _: i64, _: i64) -> Option<Vec<i64>> { None }

#[cfg(target_os = "macos")]
pub(super) fn run_fwd_graph(s: &mut GpuBitNetSession, seq: u32, wseq: u32, ste: i64) -> bool {
    let (dn, nl) = (s.cfg.dm, s.cfg.nl);
    let sd = seq * dn;
    unsafe {
        if helo_metal_opt_copy_slice(s.h_in, s.h_cur, 0, sd) == 0 { return false; }
        if ste != 2 && !s.hwq_valid {
            if !encode_quant_all_layers(s, ste) { return false; }
            s.hwq_valid = true;
        }
        for l in 0..nl {
            let ins_off = if s.saved_nl { l * sd } else { 0 };
            if helo_metal_opt_copy_to_off(s.h_cur, s.h_ins, ins_off, sd) == 0 { return false; }
            if !encode_layer_fwd(s, l, seq, wseq, ste, s.h_cur, s.h_nxt) { return false; }
            if helo_metal_opt_copy_slice(s.h_nxt, s.h_cur, 0, sd) == 0 { return false; }
        }
        helo_metal_nn_rmsnorm_fwd(s.h_cur, s.hn, s.h_hf, s.h_invf, seq, dn, 2 * nl * dn) != 0
    }
}

#[cfg(target_os = "macos")]
pub fn gpu_bitnet_bwd_step(sess_id: u64, dh_final_bits: &[i64], seq: i64, wseq: i64, ste: i64, opt_f: &[f64]) -> Option<Vec<i64>> {
    if opt_f.len() < 7 || seq <= 0 { return None; }
    let (lr_b, lr_h, bc1, bc2) = (opt_f[0] as f32, opt_f[1] as f32, opt_f[2] as f32, opt_f[3] as f32);
    let (do_zero, do_opt, do_cap) = (opt_f[4] > 0.5, opt_f[5] > 0.5, opt_f[6] > 0.5);
    with_session(sess_id, |s| {
        let (dn, nl) = (s.cfg.dm, s.cfg.nl);
        let sd = (seq as usize) * (dn as usize);
        if dh_final_bits.len() < sd || !s.ensure_scratch(seq as u32, wseq as u32, false) { return None; }
        if !upload_f64_bits_to_f32(s.h_dhf, &dh_final_bits[..sd], 0) { return None; }
        if !graph_begin() { return None; }
        let ok = run_bwd_graph(s, seq as u32, wseq.max(1) as u32, ste, (lr_b, lr_h, bc1, bc2), (do_zero, do_opt, do_cap));
        if !graph_commit_wait() || !ok { return None; }
        let mut out = vec![0i64; sd + 1];
        if !download_f32_to_f64_bits(s.h_dh, &mut out[..sd], 0) { return None; }
        let mut mn = f64::INFINITY;
        for l in 0..nl as usize { mn = mn.min((read_f32_scalar(s.h_ss, l).max(0.0) as f64).sqrt()); }
        out[sd] = (if mn.is_finite() { mn } else { 0.0 }).to_bits() as i64;
        Some(out)
    })?
}

#[cfg(not(target_os = "macos"))]
pub fn gpu_bitnet_bwd_step(_: u64, _: &[i64], _: i64, _: i64, _: i64, _: &[f64]) -> Option<Vec<i64>> { None }

#[cfg(target_os = "macos")]
pub(super) fn run_bwd_graph(
    s: &mut GpuBitNetSession, seq: u32, wseq: u32, ste: i64,
    lrs: (f32, f32, f32, f32), flags: (bool, bool, bool),
) -> bool {
    let (dn, nl) = (s.cfg.dm, s.cfg.nl);
    unsafe {
        if flags.0 && (helo_metal_opt_zero(s.hgw, s.w_len() as u32) == 0 || helo_metal_opt_zero(s.hgn, s.n_len() as u32) == 0) {
            return false;
        }
        if helo_metal_nn_rmsnorm_bwd(s.h_cur, s.hn, s.h_invf, s.h_dhf, s.h_dh, s.hgn, seq, dn, 2 * nl * dn) == 0 {
            return false;
        }
        for l in (0..nl).rev() {
            if !encode_layer_bwd(s, l, seq, wseq, ste) { return false; }
        }
    }
    let ok = encode_opt_cap_and_norms(s, lrs.0, lrs.1, lrs.2, lrs.3, flags.1, flags.2);
    if ok && flags.1 { s.hwq_valid = false; }
    ok
}

pub fn gpu_bitnet_sync_weights(sess_id: u64, w_bits: &mut [i64], n_bits: &mut [i64]) -> bool {
    with_session(sess_id, |s| {
        let (wl, nl) = (s.w_len(), s.n_len());
        w_bits.len() >= wl && n_bits.len() >= nl
            && download_f32_to_f64_bits(s.hw, &mut w_bits[..wl], 0)
            && download_f32_to_f64_bits(s.hn, &mut n_bits[..nl], 0)
    }).unwrap_or(false)
}

pub fn gpu_bitnet_sync_grads(sess_id: u64, gw_bits: &mut [i64], gn_bits: &mut [i64]) -> bool {
    with_session(sess_id, |s| {
        let (wl, nl) = (s.w_len(), s.n_len());
        gw_bits.len() >= wl && gn_bits.len() >= nl
            && download_f32_to_f64_bits(s.hgw, &mut gw_bits[..wl], 0)
            && download_f32_to_f64_bits(s.hgn, &mut gn_bits[..nl], 0)
    }).unwrap_or(false)
}

pub fn gpu_bitnet_upload_weights(sess_id: u64, w_bits: &[i64], n_bits: &[i64]) -> bool {
    with_session(sess_id, |s| {
        let (wl, nl) = (s.w_len(), s.n_len());
        let ok = w_bits.len() >= wl && n_bits.len() >= nl
            && upload_f64_bits_to_f32(s.hw, &w_bits[..wl], 0)
            && upload_f64_bits_to_f32(s.hn, &n_bits[..nl], 0);
        if ok { s.hwq_valid = false; }
        ok
    }).unwrap_or(false)
}

#[cfg(all(test, target_os = "macos"))]
mod tests {
    use super::*;
    use crate::rt::gpu::metal_bitnet_state::{create_gpu_session, free_gpu_session, GpuCfg};

    #[test]
    fn gpu_bitnet_2layer_fwd_bwd_sanity() {
        let cfg = GpuCfg { dm: 32, nh: 2, df: 64, nl: 2 };
        let wl = 4 * 2 * 32 * 32 + 3 * 2 * 64 * 32;
        let nl = (2 * 2 + 1) * 32;
        let w: Vec<i64> = (0..wl).map(|i| (((i % 11) as f64 - 5.0) * 0.015).to_bits() as i64).collect();
        let n = vec![1.0f64.to_bits() as i64; nl];
        let sid = create_gpu_session(cfg, &w, &n).unwrap();
        let hin: Vec<i64> = (0..16 * 32).map(|i| (((i % 7) as f64 - 3.0) * 0.1).to_bits() as i64).collect();
        let hf = gpu_bitnet_fwd_h(sid, &hin, 16, 16, 3).unwrap();
        assert_eq!(hf.len(), 16 * 32);
        let dhf: Vec<i64> = (0..16 * 32).map(|i| (((i % 5) as f64 - 2.0) * 0.05).to_bits() as i64).collect();
        let opt = [0.002, 0.003, 0.1, 0.001, 1.0, 1.0, 1.0];
        let dh0 = gpu_bitnet_bwd_step(sid, &dhf, 16, 16, 3, &opt).unwrap();
        assert_eq!(dh0.len(), 16 * 32 + 1);
        let min_gn = f64::from_bits(dh0[16 * 32] as u64);
        assert!(min_gn > 1e-4 && min_gn.is_finite());
        let (mut wo, mut no) = (vec![0i64; wl], vec![0i64; nl]);
        assert!(gpu_bitnet_sync_weights(sid, &mut wo, &mut no));
        assert!(wo.iter().zip(&w).any(|(&a, &b)| a != b));
        let hf_ab = gpu_bitnet_fwd_h(sid, &hin, 16, 16, 2).unwrap();
        assert!(hf_ab.iter().all(|&b| f64::from_bits(b as u64) == 0.0));
        free_gpu_session(sid);
    }
}
