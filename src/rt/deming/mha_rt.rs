// SPDX-License-Identifier: Apache-2.0

use super::batch_rt::{restore_scalars, take_scalars};
use super::par_pool::{par_for, SyncMutPtr};
use super::tensor_blas::sgemm_f32;
use crate::rt::store::{create_scalar_vec, vecs, VecStore};

#[inline]
fn f64_at(s: &[i64], i: usize) -> f64 { f64::from_bits(s[i] as u64) }

fn matmul_ab(a: &[f64], b: &[f64], m: usize, k: usize, n: usize, ta: bool, tb: bool) -> Vec<f64> {
    if m.saturating_mul(k).saturating_mul(n) >= 16_384 {
        let af: Vec<f32> = a.iter().map(|&v| v as f32).collect();
        let bf: Vec<f32> = b.iter().map(|&v| v as f32).collect();
        let mut cf = vec![0.0f32; m * n];
        sgemm_f32(&af, &bf, &mut cf, m, k, n, ta, tb);
        return cf.into_iter().map(|v| v as f64).collect();
    }
    let mut out = vec![0.0f64; m * n];
    for i in 0..m {
        for p in 0..k {
            let av = if ta { a[p * m + i] } else { a[i * k + p] };
            for j in 0..n { out[i * n + j] += av * if tb { b[j * k + p] } else { b[p * n + j] }; }
        }
    }
    out
}

fn mha_fwd_one_head(q: &[i64], k: &[i64], v: &[i64], b_off: usize, ws: usize, nh: usize, hd: usize, h: usize) -> (Vec<f64>, Vec<f64>) {
    let mut qh = vec![0.0f64; ws * hd];
    let mut kh = vec![0.0f64; ws * hd];
    let mut vh = vec![0.0f64; ws * hd];
    for t in 0..ws {
        let src = b_off + (t * nh + h) * hd;
        for d in 0..hd { qh[t * hd + d] = f64_at(q, src + d); kh[t * hd + d] = f64_at(k, src + d); vh[t * hd + d] = f64_at(v, src + d); }
    }
    let mut ph = matmul_ab(&qh, &kh, ws, hd, ws, false, true);
    let scale = 1.0 / (hd as f64).sqrt();
    for i in 0..ws {
        let row = &mut ph[i * ws..(i + 1) * ws];
        let mx = row.iter().copied().fold(f64::NEG_INFINITY, f64::max);
        for v in row.iter_mut() { *v = (*v - mx) * scale; }
    }
    super::vec_math::exp_f64_inplace(&mut ph);
    for i in 0..ws {
        let row = &mut ph[i * ws..(i + 1) * ws];
        let se: f64 = row.iter().sum();
        let inv = if se > 0.0 { 1.0 / se } else { 0.0 };
        for v in row.iter_mut() { *v *= inv; }
    }
    let oh = matmul_ab(&ph, &vh, ws, ws, hd, false, false);
    (oh, ph)
}

fn mha_bwd_one_head(
    q: &[i64], k: &[i64], v: &[i64], pb: &[i64], dout: &[i64],
    b: usize, ws: usize, nh: usize, hd: usize, h: usize,
) -> (Vec<f64>, Vec<f64>, Vec<f64>) {
    let (w_str, ps) = (ws * nh * hd, ws * ws);
    let (mut qh, mut kh, mut vh, mut doh) = (vec![0.0; ws * hd], vec![0.0; ws * hd], vec![0.0; ws * hd], vec![0.0; ws * hd]);
    for t in 0..ws {
        let s = b * w_str + (t * nh + h) * hd;
        for d in 0..hd {
            qh[t * hd + d] = f64_at(q, s + d); kh[t * hd + d] = f64_at(k, s + d);
            vh[t * hd + d] = f64_at(v, s + d); doh[t * hd + d] = f64_at(dout, s + d);
        }
    }
    let p_off = (b * nh + h) * ps;
    let ph: Vec<f64> = (0..ps).map(|i| f64_at(pb, p_off + i)).collect();
    let dvh = matmul_ab(&ph, &doh, ws, ws, hd, true, false);
    let dpt = matmul_ab(&doh, &vh, ws, hd, ws, false, true);
    let scale = 1.0 / (hd as f64).sqrt();
    let mut ds = vec![0.0f64; ps];
    for i in 0..ws {
        let mut dot_pd = 0.0;
        for j in 0..ws { dot_pd += ph[i * ws + j] * dpt[i * ws + j]; }
        for j in 0..ws { ds[i * ws + j] = ph[i * ws + j] * (dpt[i * ws + j] - dot_pd) * scale; }
    }
    let dqh = matmul_ab(&ds, &kh, ws, ws, hd, false, false);
    let dkh = matmul_ab(&ds, &qh, ws, ws, hd, true, false);
    (dqh, dkh, dvh)
}

pub fn simd_bidir_mha_fwd_f64(q_h: u64, k_h: u64, v_h: u64, meta_h: u64, probs_h: u64) -> u64 {
    let mut tbl = vecs().lock();
    let (ws, nh, hd) = match tbl.get(meta_h as usize) {
        Some(VecStore::Scalars(m)) if m.len() >= 3 => (m[0] as usize, m[1] as usize, m[2] as usize),
        _ => return create_scalar_vec(Vec::new()),
    };
    let mut probs = take_scalars(&mut tbl, probs_h);
    let (mut out, mut p_out) = (Vec::new(), Vec::new());
    if let (Some(VecStore::Scalars(q)), Some(VecStore::Scalars(k)), Some(VecStore::Scalars(v))) =
        (tbl.get(q_h as usize), tbl.get(k_h as usize), tbl.get(v_h as usize))
    {
        let w_str = ws * nh * hd;
        let bsz = q.len().checked_div(w_str).unwrap_or(0);
        let total_pairs = bsz * nh;
        out = vec![0i64; bsz * w_str];
        p_out = vec![0i64; total_pairs * ws * ws];
        let (out_p, p_ptr) = (SyncMutPtr(out.as_mut_ptr()), SyncMutPtr(p_out.as_mut_ptr()));
        par_for(total_pairs, 1, |s, e| {
            for bh in s..e {
                let (b, h) = (bh / nh, bh % nh);
                let (oh, ph) = mha_fwd_one_head(q, k, v, b * w_str, ws, nh, hd, h);
                unsafe {
                    for t in 0..ws {
                        let dst = b * w_str + (t * nh + h) * hd;
                        for d in 0..hd { out_p.write_at(dst + d, oh[t * hd + d].to_bits() as i64); }
                    }
                    for (idx, &pv) in ph.iter().enumerate() {
                        p_ptr.write_at(bh * ws * ws + idx, pv.to_bits() as i64);
                    }
                }
            }
        });
    }
    probs.extend_from_slice(&p_out);
    restore_scalars(&mut tbl, probs_h, probs);
    drop(tbl);
    create_scalar_vec(out)
}

pub fn simd_bidir_mha_bwd_f64(
    q_h: u64, k_h: u64, v_h: u64, pb_h: u64, dout_h: u64, meta_h: u64, dk_h: u64, dv_h: u64,
) -> u64 {
    let mut tbl = vecs().lock();
    let (ws, nh, hd) = match tbl.get(meta_h as usize) {
        Some(VecStore::Scalars(m)) if m.len() >= 3 => (m[0] as usize, m[1] as usize, m[2] as usize),
        _ => return create_scalar_vec(Vec::new()),
    };
    let (mut dk, mut dv) = (take_scalars(&mut tbl, dk_h), take_scalars(&mut tbl, dv_h));
    let mut dq = Vec::new();
    if let (Some(VecStore::Scalars(q)), Some(VecStore::Scalars(k)), Some(VecStore::Scalars(v)), Some(VecStore::Scalars(pb)), Some(VecStore::Scalars(dout))) =
        (tbl.get(q_h as usize), tbl.get(k_h as usize), tbl.get(v_h as usize), tbl.get(pb_h as usize), tbl.get(dout_h as usize))
    {
        let w_str = ws * nh * hd;
        let bsz = q.len().checked_div(w_str).unwrap_or(0);
        dq = vec![0i64; bsz * w_str];
        let (mut dko, mut dvo) = (vec![0i64; bsz * w_str], vec![0i64; bsz * w_str]);
        let (dq_p, dk_p, dv_p) = (SyncMutPtr(dq.as_mut_ptr()), SyncMutPtr(dko.as_mut_ptr()), SyncMutPtr(dvo.as_mut_ptr()));
        par_for(bsz * nh, 1, |s, e| {
            for bh in s..e {
                let (b, h) = (bh / nh, bh % nh);
                let (dqh, dkh, dvh) = mha_bwd_one_head(q, k, v, pb, dout, b, ws, nh, hd, h);
                unsafe {
                    for t in 0..ws {
                        let dst = b * w_str + (t * nh + h) * hd;
                        for d in 0..hd {
                            dq_p.write_at(dst + d, dqh[t * hd + d].to_bits() as i64);
                            dk_p.write_at(dst + d, dkh[t * hd + d].to_bits() as i64);
                            dv_p.write_at(dst + d, dvh[t * hd + d].to_bits() as i64);
                        }
                    }
                }
            }
        });
        dk.extend_from_slice(&dko);
        dv.extend_from_slice(&dvo);
    }
    restore_scalars(&mut tbl, dk_h, dk);
    restore_scalars(&mut tbl, dv_h, dv);
    drop(tbl);
    create_scalar_vec(dq)
}
