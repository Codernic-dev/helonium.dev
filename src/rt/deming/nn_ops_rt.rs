// SPDX-License-Identifier: Apache-2.0

use super::batch_rt::{restore_scalars, take_scalars};
use super::par_chunks::{par_chunks_mut, par_chunks_mut2};
use super::{act_rope_rt, head_retrain_rt, mha_rt};
use crate::rt::bytes_store::with_bytes_buf_mut;
use crate::rt::ffi::read_arg;
use crate::rt::store::{create_scalar_vec, vecs, VecStore};
use crate::rt::RtOp;

#[inline]
fn f64_at(s: &[i64], i: usize) -> f64 { f64::from_bits(s[i] as u64) }

pub fn simd_zero_f64(v_h: u64) {
    let mut tbl = vecs().lock();
    if let Some(VecStore::Scalars(v)) = tbl.get_mut(v_h as usize) { v.fill(0); }
}

pub fn simd_transpose_f64(src_h: u64, rows: i64, cols: i64, dst_h: u64) {
    if rows <= 0 || cols <= 0 || src_h == dst_h { return; }
    let (r, c) = (rows as usize, cols as usize);
    let mut tbl = vecs().lock();
    let mut dst = take_scalars(&mut tbl, dst_h);
    if let Some(VecStore::Scalars(src)) = tbl.get(src_h as usize) {
        if src.len() >= r * c && dst.len() >= r * c {
            for r0 in (0..r).step_by(32) {
                for c0 in (0..c).step_by(32) {
                    for rr in r0..(r0 + 32).min(r) {
                        for cc in c0..(c0 + 32).min(c) { dst[cc * r + rr] = src[rr * c + cc]; }
                    }
                }
            }
        }
    }
    restore_scalars(&mut tbl, dst_h, dst);
}

#[inline(always)]
fn trit_code(v: f64, tau: f64) -> u8 { if v > tau { 1 } else if v < -tau { 2 } else { 0 } }

fn pack_rows_and_cols(w: &[i64], off: usize, r: usize, c: usize, tau: f64) -> (Vec<u8>, Vec<u8>) {
    let (st_w, st_t) = ((c + 3) >> 2, (r + 3) >> 2);
    let (mut pb, mut tb) = (vec![0u8; r * st_w], vec![0u8; c * st_t]);
    let min_r = if r * c >= 16_384 { 16 } else { r.max(1) };
    par_chunks_mut(&mut pb, st_w, min_r, |r0, pb_c| {
        for (dr, row_out) in pb_c.chunks_exact_mut(st_w).enumerate() {
            let base = off + (r0 + dr) * c;
            for (b, slot) in row_out.iter_mut().enumerate() {
                let mut byte = 0u8;
                for s in 0..4 {
                    let cc = b * 4 + s;
                    if cc < c { byte |= trit_code(f64_at(w, base + cc), tau) << (s * 2); }
                }
                *slot = byte;
            }
        }
    });
    let min_c = if r * c >= 16_384 { 16 } else { c.max(1) };
    par_chunks_mut(&mut tb, st_t, min_c, |c0, tb_c| {
        for (dc, col_out) in tb_c.chunks_exact_mut(st_t).enumerate() {
            let cc = c0 + dc;
            for (b, slot) in col_out.iter_mut().enumerate() {
                let mut byte = 0u8;
                for s in 0..4 {
                    let rr = b * 4 + s;
                    if rr < r { byte |= trit_code(f64_at(w, off + rr * c + cc), tau) << (s * 2); }
                }
                *slot = byte;
            }
        }
    });
    (pb, tb)
}

pub fn simd_pack_ternary_dual(w_h: u64, off: i64, rows: i64, cols: i64, p_h: u64, t_h: u64) -> f64 {
    if rows <= 0 || cols <= 0 || off < 0 { return 0.001; }
    let (o, r, c) = (off as usize, rows as usize, cols as usize);
    let tot = r * c;
    let (gamma, pb, tb) = {
        let g = vecs().lock();
        let Some(VecStore::Scalars(w)) = g.get(w_h as usize) else { return 0.001; };
        if o + tot > w.len() { return 0.001; }
        let abs_s: f64 = w[o..o + tot].iter().map(|&v| f64::from_bits(v as u64).abs()).sum();
        let gamma = (abs_s / tot as f64).max(0.001);
        let (pb, tb) = pack_rows_and_cols(w, o, r, c, 0.5 * gamma);
        (gamma, pb, tb)
    };
    let _ = with_bytes_buf_mut(p_h, |b| b.extend_from_slice(&pb));
    let _ = with_bytes_buf_mut(t_h, |b| b.extend_from_slice(&tb));
    gamma
}

pub fn simd_rmsnorm_fwd_f64(x_h: u64, g_h: u64, g_off: i64, seq: i64, d: i64, inv_h: u64) -> u64 {
    if seq <= 0 || d <= 0 || g_off < 0 { return create_scalar_vec(Vec::new()); }
    let (s, dim, go) = (seq as usize, d as usize, g_off as usize);
    let out = {
        let mut tbl = vecs().lock();
        let mut inv = take_scalars(&mut tbl, inv_h);
        let mut out = vec![0i64; s * dim];
        if let (Some(VecStore::Scalars(x)), Some(VecStore::Scalars(g))) = (tbl.get(x_h as usize), tbl.get(g_h as usize)) {
            if x.len() >= s * dim && g.len() >= go + dim {
                let iv0 = inv.len();
                inv.resize(iv0 + s, 0);
                let min_r = (16_384 / dim.max(1)).max(16);
                par_chunks_mut2(&mut out, dim, &mut inv[iv0..iv0 + s], 1, min_r, |t0, out_c, inv_c| {
                    for (dt, (dst, iv_slot)) in out_c.chunks_exact_mut(dim).zip(inv_c.iter_mut()).enumerate() {
                        let b = (t0 + dt) * dim;
                        let ss: f64 = (0..dim).map(|k| { let v = f64_at(x, b + k); v * v }).sum();
                        let iv = 1.0 / (ss / dim as f64 + 1e-6).sqrt();
                        *iv_slot = iv.to_bits() as i64;
                        for (k, slot) in dst.iter_mut().enumerate().take(dim) {
                            *slot = (f64_at(x, b + k) * iv * f64_at(g, go + k)).to_bits() as i64;
                        }
                    }
                });
            }
        }
        restore_scalars(&mut tbl, inv_h, inv);
        out
    };
    create_scalar_vec(out)
}

pub fn simd_rmsnorm_bwd_f64(x_h: u64, g_h: u64, inv_h: u64, dy_h: u64, dg_h: u64, meta_h: u64) -> u64 {
    let mut tbl = vecs().lock();
    let (s, dim, go) = match tbl.get(meta_h as usize) {
        Some(VecStore::Scalars(m)) if m.len() >= 3 => (m[0] as usize, m[1] as usize, m[2] as usize),
        _ => return create_scalar_vec(Vec::new()),
    };
    let mut dg = take_scalars(&mut tbl, dg_h);
    let mut dx = vec![0i64; s * dim];
    if let (Some(VecStore::Scalars(x)), Some(VecStore::Scalars(g)), Some(VecStore::Scalars(iv)), Some(VecStore::Scalars(dy))) =
        (tbl.get(x_h as usize), tbl.get(g_h as usize), tbl.get(inv_h as usize), tbl.get(dy_h as usize))
    {
        if x.len() >= s * dim && dy.len() >= s * dim && iv.len() >= s && g.len() >= go + dim && dg.len() >= go + dim {
            let min_r = if s * dim >= 16_384 { (s / 8).max(1) } else { s.max(1) };
            let dg_acc = std::sync::Mutex::new(vec![0.0f64; dim]);
            par_chunks_mut(&mut dx, dim, min_r, |t0, dx_c| {
                let mut ldg = vec![0.0f64; dim];
                for (dt, dst) in dx_c.chunks_exact_mut(dim).enumerate() {
                    let (b, inv) = ((t0 + dt) * dim, f64_at(iv, t0 + dt));
                    let dot: f64 = (0..dim).map(|k| f64_at(dy, b + k) * f64_at(g, go + k) * f64_at(x, b + k)).sum();
                    let coeff = (inv * inv * inv / dim as f64) * dot;
                    for (k, slot) in dst.iter_mut().enumerate() {
                        let (xv, dyv, gv) = (f64_at(x, b + k), f64_at(dy, b + k), f64_at(g, go + k));
                        *slot = (inv * dyv * gv - coeff * xv).to_bits() as i64;
                        ldg[k] += dyv * xv * inv;
                    }
                }
                let mut acc = dg_acc.lock().unwrap_or_else(|e| e.into_inner());
                for (a, l) in acc.iter_mut().zip(ldg.iter()) { *a += *l; }
            });
            let acc = dg_acc.into_inner().unwrap_or_else(|e| e.into_inner());
            for (k, &v) in acc.iter().enumerate() { dg[go + k] = (f64_at(&dg, go + k) + v).to_bits() as i64; }
        }
    }
    restore_scalars(&mut tbl, dg_h, dg);
    drop(tbl);
    create_scalar_vec(dx)
}

pub fn dispatch_nn_accel(op: u64, a: usize) -> Option<u64> {
    if op == RtOp::SimdZeroF64 as u64 { simd_zero_f64(read_arg(a, 0)); return Some(0); }
    if op == RtOp::SimdPackTernaryDual as u64 {
        return Some(simd_pack_ternary_dual(read_arg(a, 0), read_arg(a, 1) as i64, read_arg(a, 2) as i64, read_arg(a, 3) as i64, read_arg(a, 4), read_arg(a, 5)).to_bits());
    }
    if op == RtOp::SimdTransposeF64 as u64 { simd_transpose_f64(read_arg(a, 0), read_arg(a, 1) as i64, read_arg(a, 2) as i64, read_arg(a, 3)); return Some(0); }
    if op == RtOp::SimdRmsnormFwdF64 as u64 { return Some(simd_rmsnorm_fwd_f64(read_arg(a, 0), read_arg(a, 1), read_arg(a, 2) as i64, read_arg(a, 3) as i64, read_arg(a, 4) as i64, read_arg(a, 5))); }
    if op == RtOp::SimdRmsnormBwdF64 as u64 { return Some(simd_rmsnorm_bwd_f64(read_arg(a, 0), read_arg(a, 1), read_arg(a, 2), read_arg(a, 3), read_arg(a, 4), read_arg(a, 5))); }
    if op == RtOp::SimdSwigluFwdF64 as u64 { return Some(act_rope_rt::simd_swiglu_fwd_f64(read_arg(a, 0), read_arg(a, 1))); }
    if op == RtOp::SimdSwigluBwdF64 as u64 { act_rope_rt::simd_swiglu_bwd_f64(read_arg(a, 0), read_arg(a, 1), read_arg(a, 2), read_arg(a, 3), read_arg(a, 4)); return Some(0); }
    if op == RtOp::SimdRopeApplyF64 as u64 { act_rope_rt::simd_rope_apply_f64(read_arg(a, 0), read_arg(a, 1) as i64, read_arg(a, 2) as i64, read_arg(a, 3) as i64, read_arg(a, 4) != 0); return Some(0); }
    if op == RtOp::SimdBidirMhaFwdF64 as u64 { return Some(mha_rt::simd_bidir_mha_fwd_f64(read_arg(a, 0), read_arg(a, 1), read_arg(a, 2), read_arg(a, 3), read_arg(a, 4))); }
    if op == RtOp::SimdBidirMhaBwdF64 as u64 { return Some(mha_rt::simd_bidir_mha_bwd_f64(read_arg(a, 0), read_arg(a, 1), read_arg(a, 2), read_arg(a, 3), read_arg(a, 4), read_arg(a, 5), read_arg(a, 6), read_arg(a, 7))); }
    if op == RtOp::SimdVocabPtrLossDz as u64 { return Some(head_retrain_rt::simd_vocab_ptr_loss_dz(read_arg(a, 0), read_arg(a, 1), read_arg(a, 2), read_arg(a, 3), read_arg(a, 4))); }
    if op == RtOp::SimdRetrainAdamwFused as u64 { head_retrain_rt::simd_retrain_adamw_fused(read_arg(a, 0), read_arg(a, 1), read_arg(a, 2), read_arg(a, 3), read_arg(a, 4), read_arg(a, 5), read_arg(a, 6)); return Some(0); }
    super::gpu_session_rt::dispatch_gpu_simd(op, a)
}
