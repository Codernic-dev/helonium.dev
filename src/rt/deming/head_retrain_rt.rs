// SPDX-License-Identifier: Apache-2.0

use super::batch_rt::{restore_scalars, take_scalars};
use super::par_pool::{par_for, SyncMutPtr};
use super::tensor_ops::with_tensor;
use crate::rt::bytes_store::with_bytes_buf;
use crate::rt::store::{create_scalar_vec, vecs, VecStore};

#[inline]
fn f64_at(s: &[i64], i: usize) -> f64 { f64::from_bits(s[i] as u64) }

fn compute_row_dz(
    zv_row: &[f64], vocab: usize, nm: usize, y: usize, gt: f64, pc: f64, inv_sd: f64, dst: &mut [i64],
) -> (f64, f64, f64) {
    let mut mx = f64::NEG_INFINITY;
    for &z in zv_row { let s = z * inv_sd; if s > mx { mx = s; } }
    let mut pv = vec![0.0f64; vocab];
    for (v, &z) in zv_row.iter().enumerate() { pv[v] = z * inv_sd - mx; }
    super::vec_math::exp_f64_inplace(&mut pv);
    let se: f64 = pv.iter().sum();
    let inv_se = 1.0 / se;
    let p_voc = if y < vocab { pv[y] * inv_se } else { 0.0 };
    let p_mix = (1.0 - gt) * p_voc + gt * pc;
    let nf = nm.max(1) as f64;
    let loss = -(p_mix + 1e-12).ln() / nf;
    let dl_dmix = -1.0 / (nf * (p_mix + 1e-12));
    let dl_du = dl_dmix * (pc - p_voc) * gt * (1.0 - gt);
    let (dl_dc, scale_pv) = (dl_dmix * gt, dl_dmix * (1.0 - gt) * p_voc * inv_sd);
    for (v, &ev) in pv.iter().enumerate() {
        let ind = if v == y { 1.0 } else { 0.0 };
        dst[v] = (scale_pv * (ind - ev * inv_se)).to_bits() as i64;
    }
    (loss, dl_du, dl_dc)
}

pub fn simd_vocab_ptr_loss_dz(zv_th: u64, gt_h: u64, y_h: u64, pc_h: u64, dz_all_h: u64) -> u64 {
    let mut meta_out = Vec::new();
    let mut tbl = vecs().lock();
    let mut dz_all = take_scalars(&mut tbl, dz_all_h);
    if let (Some(VecStore::Scalars(gtv)), Some(VecStore::Scalars(yv)), Some(VecStore::Scalars(pcv))) =
        (tbl.get(gt_h as usize), tbl.get(y_h as usize), tbl.get(pc_h as usize))
    {
        let nm = yv.len().min(gtv.len());
        if nm > 0 && pcv.len() > nm {
            let inv_sd = f64_at(pcv, nm);
            let mut row_stats = vec![(0.0f64, 0.0f64, 0.0f64); nm];
            let mut dz_flat = Vec::new();
            let vocab = with_tensor(zv_th, |t| {
                let v = t.cols;
                dz_flat.resize(nm * v, 0i64);
                let (dz_p, rs_p) = (SyncMutPtr(dz_flat.as_mut_ptr()), SyncMutPtr(row_stats.as_mut_ptr()));
                par_for(nm, 1, |r0, r1| {
                    for (r, &y_raw) in yv.iter().enumerate().take(r1).skip(r0) {
                        let row = &t.data[r * v..(r + 1) * v];
                        let y = y_raw.max(0) as usize;
                        let (gt, pc) = (f64_at(gtv, r), f64_at(pcv, r));
                        let dz_dst = unsafe { dz_p.slice_mut(r * v, v) };
                        let st = compute_row_dz(row, v, nm, y, gt, pc, inv_sd, dz_dst);
                        unsafe { rs_p.write_at(r, st); }
                    }
                });
                v
            }).unwrap_or(0);
            let _ = vocab;
            dz_all.extend_from_slice(&dz_flat);
            let tot_loss: f64 = row_stats.iter().map(|(l, _, _)| *l).sum();
            meta_out.push(tot_loss.to_bits() as i64);
            for (_, du, dc) in row_stats {
                meta_out.push(du.to_bits() as i64);
                meta_out.push(dc.to_bits() as i64);
            }
        }
    }
    restore_scalars(&mut tbl, dz_all_h, dz_all);
    drop(tbl);
    create_scalar_vec(meta_out)
}

pub fn simd_retrain_adamw_fused(w_h: u64, anc_h: u64, g_h: u64, mv_h: u64, vv_h: u64, rig_h: u64, meta_h: u64) {
    if w_h == anc_h || w_h == g_h || w_h == mv_h || w_h == vv_h || mv_h == vv_h { return; }
    let (b1, b2, wd) = (0.9f64, 0.999f64, 0.01f64);
    let _ = with_bytes_buf(rig_h, |rig| {
        let mut tbl = vecs().lock();
        let (ro, lr, bc1, bc2) = match tbl.get(meta_h as usize) {
            Some(VecStore::Scalars(m)) if m.len() >= 4 => (f64_at(m, 0).max(0.0) as usize, f64_at(m, 1), f64_at(m, 2), f64_at(m, 3)),
            _ => return,
        };
        let (mut w, mut mv, mut vv) = (take_scalars(&mut tbl, w_h), take_scalars(&mut tbl, mv_h), take_scalars(&mut tbl, vv_h));
        if let (Some(VecStore::Scalars(anc)), Some(VecStore::Scalars(gr))) = (tbl.get(anc_h as usize), tbl.get(g_h as usize)) {
            let n = w.len().min(anc.len()).min(gr.len()).min(mv.len()).min(vv.len());
            if !crate::rt::gpu::metal_ops::metal_retrain_adamw_f64(&mut w, anc, gr, &mut mv, &mut vv, (rig, ro), lr, bc1, bc2) {
                let rl = rig.len();
                let (wp, mp, vp) = (SyncMutPtr(w.as_mut_ptr()), SyncMutPtr(mv.as_mut_ptr()), SyncMutPtr(vv.as_mut_ptr()));
                par_for(n, 8192, |s, e| {
                    let (wc, mc, vc) = unsafe { (wp.slice_mut(s, e - s), mp.slice_mut(s, e - s), vp.slice_mut(s, e - s)) };
                    for k in 0..wc.len() {
                        let i = s + k;
                        let rn = if ro + i < rl { (rig[ro + i] as f64) / 255.0 } else { 0.0 };
                        let (cur, av, gv) = (f64_at(wc, k), f64_at(anc, i), f64_at(gr, i));
                        let geff = gv + 0.45 * rn * (cur - av);
                        let mn = b1 * f64_at(mc, k) + (1.0 - b1) * geff;
                        let vn = b2 * f64_at(vc, k) + (1.0 - b2) * geff * geff;
                        mc[k] = mn.to_bits() as i64;
                        vc[k] = vn.to_bits() as i64;
                        let lre = lr * (1.0 - 0.9 * rn);
                        let dw = (-lre * wd) * cur - lre * (mn / bc1) / ((vn / bc2).sqrt() + 1e-8);
                        wc[k] = (cur + dw).to_bits() as i64;
                    }
                });
            }
        }
        restore_scalars(&mut tbl, w_h, w);
        restore_scalars(&mut tbl, mv_h, mv);
        restore_scalars(&mut tbl, vv_h, vv);
    });
}
