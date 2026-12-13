// SPDX-License-Identifier: Apache-2.0

use super::batch_rt::{restore_scalars, take_scalars};
use super::par_pool::{par_for, SyncMutPtr};
use crate::rt::bytes_store::{with_bytes_buf, with_bytes_buf_mut};
use crate::rt::store::{create_scalar_vec, vecs, VecStore};

pub fn simd_slice_f64(v_h: u64, off: i64, n: i64) -> u64 {
    if n <= 0 { return create_scalar_vec(Vec::new()); }
    let count = n as usize;
    let out = {
        let g = vecs().lock();
        match g.get(v_h as usize) {
            Some(VecStore::Scalars(v)) if off >= 0 && (off + n) <= v.len() as i64 => v[(off as usize)..((off + n) as usize)].to_vec(),
            Some(VecStore::Scalars(v)) => (0..count).map(|i| { let idx = off + i as i64; if idx >= 0 && idx < v.len() as i64 { v[idx as usize] } else { 0 } }).collect(),
            _ => vec![0i64; count],
        }
    };
    create_scalar_vec(out)
}

pub fn simd_fill_retrain_grad(w_h: u64, anc_h: u64, g_h: u64, rig_h: u64, r_off: i64, out_h: u64) {
    if out_h == w_h || out_h == anc_h || out_h == g_h {
        return;
    }
    let _ = with_bytes_buf(rig_h, |rig| {
        let mut tbl = vecs().lock();
        let mut out = take_scalars(&mut tbl, out_h);
        if let (
            Some(VecStore::Scalars(w)),
            Some(VecStore::Scalars(anc)),
            Some(VecStore::Scalars(gr)),
        ) = (tbl.get(w_h as usize), tbl.get(anc_h as usize), tbl.get(g_h as usize))
        {
            let n = w.len().min(anc.len()).min(gr.len()).min(out.len());
            let (ro, rl) = (r_off.max(0) as usize, rig.len());
            for i in 0..n {
                let rn = if ro + i < rl { (rig[ro + i] as f64) / 255.0 } else { 0.0 };
                let val = f64::from_bits(gr[i] as u64)
                    + 0.45 * rn * (f64::from_bits(w[i] as u64) - f64::from_bits(anc[i] as u64));
                out[i] = val.to_bits() as i64;
            }
        }
        restore_scalars(&mut tbl, out_h, out);
    });
}

pub fn simd_push_rigidity(buf_h: u64, w_h: u64, g_h: u64, is_bl: bool) {
    let tmp = {
        let tbl = vecs().lock();
        let (Some(VecStore::Scalars(w)), Some(VecStore::Scalars(gr))) =
            (tbl.get(w_h as usize), tbl.get(g_h as usize))
        else {
            return;
        };
        let tau = if is_bl {
            let acc: f64 = w.iter().map(|&r| f64::from_bits(r as u64).abs()).sum();
            let gm = if w.is_empty() { 0.001 } else { (acc / (w.len() as f64)).max(0.001) };
            0.5 * gm
        } else {
            0.0
        };
        let n = w.len().min(gr.len());
        let mut out = Vec::with_capacity(n);
        for i in 0..n {
            if is_bl && f64::from_bits(w[i] as u64).abs() < tau {
                out.push(0u8);
            } else {
                let sc = (f64::from_bits(gr[i] as u64).abs() * 200.0) as i64;
                out.push((160 + sc).min(240) as u8);
            }
        }
        out
    };
    let _ = with_bytes_buf_mut(buf_h, |b| b.extend_from_slice(&tmp));
}

pub fn simd_zeros_f64(n: i64) -> u64 {
    if n <= 0 { create_scalar_vec(Vec::new()) } else { create_scalar_vec(vec![0i64; n as usize]) }
}

fn accum_dw_small(dy_h: u64, x_h: u64, dw_h: u64, s: usize, od: usize, id: usize, wo: usize) {
    let dt = {
        let g = vecs().lock();
        let (Some(VecStore::Scalars(dy)), Some(VecStore::Scalars(x))) = (g.get(dy_h as usize), g.get(x_h as usize)) else { return; };
        super::vec_math::accum_dw_f64_fallback(dy, x, s, od, id)
    };
    let mut g = vecs().lock();
    if let Some(VecStore::Scalars(dw)) = g.get_mut(dw_h as usize) {
        for (idx, v) in dt.iter().take(dw.len().saturating_sub(wo)).enumerate() {
            dw[wo + idx] = (f64::from_bits(dw[wo + idx] as u64) + v).to_bits() as i64;
        }
    }
}

pub fn simd_accum_dw_outer(dy_h: u64, x_h: u64, dw_h: u64, seq: i64, out_d: i64, in_d: i64, w_off: i64) {
    if seq <= 0 || out_d <= 0 || in_d <= 0 || w_off < 0 { return; }
    let (s, od, id, wo) = (seq as usize, out_d as usize, in_d as usize, w_off as usize);
    let ops = od.saturating_mul(s).saturating_mul(id);
    if ops < 131_072 { accum_dw_small(dy_h, x_h, dw_h, s, od, id, wo); return; }
    super::vec_math::with_f32_scratch3(s * od, s * id, od * id, |af, bf, cf| {
        let ok = {
            let g = vecs().lock();
            match (g.get(dy_h as usize), g.get(x_h as usize)) {
                (Some(VecStore::Scalars(dy)), Some(VecStore::Scalars(x))) => {
                    super::vec_math::par_bits_to_f32_fill(&dy[..(s * od).min(dy.len())], &mut af[..s * od]);
                    super::vec_math::par_bits_to_f32_fill(&x[..(s * id).min(x.len())], &mut bf[..s * id]);
                    true
                }
                _ => false,
            }
        };
        if !ok { return; }
        if ops < 32_000_000 || !crate::rt::gpu::metal_ops::metal_sgemm_ex(af, bf, cf, od, s, id, true, false) {
            super::tensor_blas::sgemm_f32(af, bf, cf, od, s, id, true, false);
        }
        let mut g = vecs().lock();
        let mut dw = take_scalars(&mut g, dw_h);
        let lim = dw.len().saturating_sub(wo).min(od * id);
        if lim > 0 { super::vec_math::par_f32_add_to_bits(&cf[..lim], &mut dw[wo..wo + lim]); }
        restore_scalars(&mut g, dw_h, dw);
    });
}

fn quantize_f64_rows(x_h: u64, b: usize, c: usize) -> Option<(Vec<f64>, Vec<i8>)> {
    let g = vecs().lock();
    let Some(VecStore::Scalars(xs)) = g.get(x_h as usize) else { return None; };
    let (mut scales, mut x_i8) = (vec![0.0f64; b], vec![0i8; b * c]);
    let (sc_p, x_p) = (SyncMutPtr(scales.as_mut_ptr()), SyncMutPtr(x_i8.as_mut_ptr()));
    let min_rows = (16_384 / c.max(1)).max(16);
    par_for(b, min_rows, |t0, t1| {
        for t in t0..t1 {
            let base = t * c;
            if base + c <= xs.len() {
                let row = &xs[base..base + c];
                let mut mx = 0.0f64;
                for &raw in row { mx = mx.max(f64::from_bits(raw as u64).abs()); }
                let sc = if mx > 1e-6 { mx / 127.0 } else { 1e-6 };
                let inv = 1.0 / sc;
                unsafe {
                    sc_p.write_at(t, sc);
                    let dst = x_p.slice_mut(base, c);
                    for j in 0..c {
                        dst[j] = (f64::from_bits(row[j] as u64) * inv).round().clamp(-127.0, 127.0) as i8;
                    }
                }
            } else {
                let mx = (0..c).filter_map(|j| xs.get(base + j)).fold(0.0f64, |acc, &raw| acc.max(f64::from_bits(raw as u64).abs()));
                let sc = if mx > 1e-6 { mx / 127.0 } else { 1e-6 };
                unsafe {
                    sc_p.write_at(t, sc);
                    let dst = x_p.slice_mut(base, c);
                    for (j, slot) in dst.iter_mut().enumerate().take(c) {
                        let v = xs.get(base + j).map(|&raw| f64::from_bits(raw as u64)).unwrap_or(0.0);
                        *slot = (v / sc).round().clamp(-127.0, 127.0) as i8;
                    }
                }
            }
        }
    });
    Some((scales, x_i8))
}

pub fn simd_ternary_gemm_batch(w_h: u64, x_h: u64, gamma: f64, bsz: i64, rows: i64, cols: i64) -> u64 {
    if bsz <= 0 || rows <= 0 || cols <= 0 { return create_scalar_vec(Vec::new()); }
    let (b, r, c) = (bsz as usize, rows as usize, cols as usize);
    let Some((scales, x_i8)) = quantize_f64_rows(x_h, b, c) else { return create_scalar_vec(Vec::new()); };
    #[cfg(target_os = "macos")]
    if let Some(bits) = with_bytes_buf(w_h, |wb| {
        super::tensor_blas::ternary_gemm_amx(wb, &x_i8, &scales, gamma, b, r, c)
    }).flatten() {
        return create_scalar_vec(bits);
    }
    let mut out_f64 = vec![0.0f64; b * r];
    let ok_gpu = with_bytes_buf(w_h, |wb| {
        if crate::rt::gpu::metal_compute::metal_ternary_gemm(wb, &x_i8, &scales, gamma, b, r, c, &mut out_f64) { return true; }
        let out_p = SyncMutPtr(out_f64.as_mut_ptr());
        par_for(b, 1, |t0, t1| {
            let mut tmp = vec![0i32; r];
            for t in t0..t1 {
                crate::rt::simd_par::ternary_matvec_slice_cpu(wb, &x_i8[t * c..(t + 1) * c], &mut tmp, r, c, 1);
                let mul = gamma * scales[t];
                let dst = unsafe { out_p.slice_mut(t * r, r) };
                for j in 0..r { dst[j] = (tmp[j] as f64) * mul; }
            }
        });
        true
    }).unwrap_or(false);
    if !ok_gpu { return create_scalar_vec(Vec::new()); }
    create_scalar_vec(out_f64.into_iter().map(|v| v.to_bits() as i64).collect())
}
