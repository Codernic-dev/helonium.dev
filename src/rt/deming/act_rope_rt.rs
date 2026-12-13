// SPDX-License-Identifier: Apache-2.0

use super::batch_rt::{restore_scalars, take_scalars};
use super::par_pool::{par_for, SyncMutPtr};
use crate::rt::store::{create_scalar_vec, vecs, VecStore};

#[inline]
fn f64_at(s: &[i64], i: usize) -> f64 { f64::from_bits(s[i] as u64) }

pub fn simd_swiglu_fwd_f64(g_h: u64, u_h: u64) -> u64 {
    let out = {
        let tbl = vecs().lock();
        let (Some(VecStore::Scalars(g)), Some(VecStore::Scalars(u))) = (tbl.get(g_h as usize), tbl.get(u_h as usize)) else {
            return create_scalar_vec(Vec::new());
        };
        let n = g.len().min(u.len());
        let mut out = vec![0i64; n];
        let out_p = SyncMutPtr(out.as_mut_ptr());
        par_for(n, 16_384, |s, e| {
            let (len, dst) = (e - s, unsafe { out_p.slice_mut(s, e - s) });
            let mut exps = vec![0.0f64; len];
            for (k, ev) in exps.iter_mut().enumerate() { *ev = -f64_at(g, s + k); }
            super::vec_math::exp_f64_inplace(&mut exps);
            for k in 0..len {
                let gv = f64_at(g, s + k);
                dst[k] = (gv / (1.0 + exps[k]) * f64_at(u, s + k)).to_bits() as i64;
            }
        });
        out
    };
    create_scalar_vec(out)
}

pub fn simd_swiglu_bwd_f64(g_h: u64, u_h: u64, da_h: u64, dg_h: u64, du_h: u64) {
    if dg_h == du_h || dg_h == g_h || du_h == u_h { return; }
    let mut tbl = vecs().lock();
    let (mut dg, mut du) = (take_scalars(&mut tbl, dg_h), take_scalars(&mut tbl, du_h));
    if let (Some(VecStore::Scalars(g)), Some(VecStore::Scalars(u)), Some(VecStore::Scalars(da))) =
        (tbl.get(g_h as usize), tbl.get(u_h as usize), tbl.get(da_h as usize))
    {
        let n = g.len().min(u.len()).min(da.len()).min(dg.len()).min(du.len());
        let (dg_p, du_p) = (SyncMutPtr(dg.as_mut_ptr()), SyncMutPtr(du.as_mut_ptr()));
        par_for(n, 16_384, |s, e| {
            let (len, c_dg, c_du) = (e - s, unsafe { dg_p.slice_mut(s, e - s) }, unsafe { du_p.slice_mut(s, e - s) });
            let mut exps = vec![0.0f64; len];
            for (k, ev) in exps.iter_mut().enumerate() { *ev = -f64_at(g, s + k); }
            super::vec_math::exp_f64_inplace(&mut exps);
            for k in 0..len {
                let (gv, uv, dav) = (f64_at(g, s + k), f64_at(u, s + k), f64_at(da, s + k));
                let sig = 1.0 / (1.0 + exps[k]);
                c_du[k] = (dav * gv * sig).to_bits() as i64;
                c_dg[k] = (dav * uv * sig * (1.0 + gv * (1.0 - sig))).to_bits() as i64;
            }
        });
    }
    restore_scalars(&mut tbl, dg_h, dg);
    restore_scalars(&mut tbl, du_h, du);
}

pub fn simd_rope_apply_f64(buf_h: u64, win_seq: i64, n_heads: i64, hd: i64, inv_dir: bool) {
    if win_seq <= 0 || n_heads <= 0 || hd <= 1 { return; }
    let (ws, nh, hdim, half) = (win_seq as usize, n_heads as usize, hd as usize, (hd / 2) as usize);
    let mut tbl = vecs().lock();
    let Some(VecStore::Scalars(buf)) = tbl.get_mut(buf_h as usize) else { return; };
    let bsz = (buf.len() / (nh * hdim)) / ws;
    if bsz == 0 { return; }
    let fr: Vec<f64> = (0..half).map(|k| 1.0 / 10000.0f64.powf((2 * k) as f64 / hdim as f64)).collect();
    let mut cs = vec![0.0f64; ws * half * 2];
    for t in 0..ws {
        for k in 0..half {
            let ang = if inv_dir { -(t as f64 * fr[k]) } else { t as f64 * fr[k] };
            cs[t * half + k] = ang.cos();
            cs[ws * half + t * half + k] = ang.sin();
        }
    }
    let w_str = ws * nh * hdim;
    let bp = SyncMutPtr(buf.as_mut_ptr());
    par_for(bsz, 4, |b0, b1| {
        for b in b0..b1 {
            let b_slice = unsafe { bp.slice_mut(b * w_str, w_str) };
            for t in 0..ws {
                for h in 0..nh {
                    for k in 0..half {
                        let i0 = (t * nh + h) * hdim + 2 * k;
                        let (c, s) = (cs[t * half + k], cs[ws * half + t * half + k]);
                        let (x0, x1) = (f64_at(b_slice, i0), f64_at(b_slice, i0 + 1));
                        b_slice[i0] = (x0 * c - x1 * s).to_bits() as i64;
                        b_slice[i0 + 1] = (x0 * s + x1 * c).to_bits() as i64;
                    }
                }
            }
        }
    });
}
