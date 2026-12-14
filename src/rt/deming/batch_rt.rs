// SPDX-License-Identifier: Apache-2.0

use crate::rt::bytes_store::{with_bytes_buf, with_bytes_buf_mut};
use crate::rt::store::{create_scalar_vec, vecs, VecStore};

pub fn simd_bytes_push_f32_vec(bytes_h: u64, vec_h: u64) {
    let tmp = {
        let g = vecs().lock();
        let Some(VecStore::Scalars(v)) = g.get(vec_h as usize) else { return; };
        let mut buf = Vec::with_capacity(v.len().saturating_mul(4));
        for &raw in v {
            let x = f64::from_bits(raw as u64);
            let c = if !x.is_finite() || x.abs() < 1e-30 { 0.0f32 } else { x as f32 };
            buf.extend_from_slice(&c.to_le_bytes());
        }
        buf
    };
    let _ = with_bytes_buf_mut(bytes_h, |b| b.extend_from_slice(&tmp));
}

pub fn simd_bytes_read_f32_vec(ptr: u64, len: u64, off: i64, n: i64) -> u64 {
    if n <= 0 || off < 0 {
        return create_scalar_vec(Vec::new());
    }
    let (count, start, total_len) = (n as usize, off as usize, len as usize);
    let avail = total_len.saturating_sub(start);
    let byte_count = count.saturating_mul(4).min(avail);
    let slice = if ptr == 0 || byte_count == 0 {
        Vec::new()
    } else {
        crate::rt::ffi::read_jit_bytes(ptr.saturating_add(start as u64), byte_count as u64)
    };
    let mut out = Vec::with_capacity(count);
    for i in 0..count {
        let val = i
            .checked_mul(4)
            .and_then(|b| slice.get(b..b + 4))
            .map(|b| {
                let f = f32::from_le_bytes([b[0], b[1], b[2], b[3]]);
                if f.is_finite() { f as f64 } else { 0.0 }
            })
            .unwrap_or(0.0);
        out.push(val.to_bits() as i64);
    }
    create_scalar_vec(out)
}

pub(super) fn take_scalars(g: &mut [VecStore], h: u64) -> Vec<i64> {
    match g.get_mut(h as usize) {
        Some(VecStore::Scalars(v)) => std::mem::take(v),
        _ => Vec::new(),
    }
}

pub(super) fn restore_scalars(g: &mut [VecStore], h: u64, v: Vec<i64>) {
    if let Some(VecStore::Scalars(dst)) = g.get_mut(h as usize) {
        *dst = v;
    }
}

pub fn simd_adamw_f64(w_h: u64, g_h: u64, mv_h: u64, vv_h: u64, lr: f64, step: i64) {
    if w_h == g_h || w_h == mv_h || w_h == vv_h || mv_h == vv_h { return; }
    let (b1, b2, wd) = (0.9f64, 0.999f64, 0.01f64);
    let (bc1, bc2) = (1.0 - b1.powf(step as f64), 1.0 - b2.powf(step as f64));
    let mut tbl = vecs().lock();
    let (mut w, mut mv, mut vv) = (take_scalars(&mut tbl, w_h), take_scalars(&mut tbl, mv_h), take_scalars(&mut tbl, vv_h));
    if let Some(VecStore::Scalars(gr)) = tbl.get(g_h as usize) {
        if !crate::rt::gpu::metal_compute::metal_adamw_f64(&mut w, gr, &mut mv, &mut vv, None, lr, bc1, bc2) {
            let n = w.len().min(gr.len()).min(mv.len()).min(vv.len());
            for i in 0..n {
                let gv = f64::from_bits(gr[i] as u64);
                let mn = b1 * f64::from_bits(mv[i] as u64) + (1.0 - b1) * gv;
                let vn = b2 * f64::from_bits(vv[i] as u64) + (1.0 - b2) * gv * gv;
                mv[i] = mn.to_bits() as i64;
                vv[i] = vn.to_bits() as i64;
                let cur = f64::from_bits(w[i] as u64);
                let upd = cur * (1.0 - lr * wd) - lr * (mn / bc1) / ((vn / bc2).sqrt() + 1e-8);
                w[i] = upd.to_bits() as i64;
            }
        }
    }
    restore_scalars(&mut tbl, w_h, w);
    restore_scalars(&mut tbl, mv_h, mv);
    restore_scalars(&mut tbl, vv_h, vv);
}

fn read_retrain_meta(tbl: &[VecStore], meta_h: u64) -> Option<(usize, f64, f64, f64)> {
    let Some(VecStore::Scalars(m)) = tbl.get(meta_h as usize) else { return None; };
    if m.len() < 4 { return None; }
    let r_off = f64::from_bits(m[0] as u64) as i64;
    let lr = f64::from_bits(m[1] as u64);
    let bc1 = f64::from_bits(m[2] as u64);
    let bc2 = f64::from_bits(m[3] as u64);
    Some((r_off.max(0) as usize, lr, bc1, bc2))
}

pub fn simd_retrain_adamw_f64(w_h: u64, gr_h: u64, mv_h: u64, vv_h: u64, rig_h: u64, meta_h: u64) {
    if w_h == gr_h || w_h == mv_h || w_h == vv_h || mv_h == vv_h { return; }
    let (b1, b2, wd) = (0.9f64, 0.999f64, 0.01f64);
    let _ = with_bytes_buf(rig_h, |rig| {
        let mut tbl = vecs().lock();
        let Some((r_off, lr, bc1, bc2)) = read_retrain_meta(&tbl, meta_h) else { return; };
        let (mut w, mut mv, mut vv) = (take_scalars(&mut tbl, w_h), take_scalars(&mut tbl, mv_h), take_scalars(&mut tbl, vv_h));
        if let Some(VecStore::Scalars(gr)) = tbl.get(gr_h as usize) {
            if !crate::rt::gpu::metal_compute::metal_adamw_f64(&mut w, gr, &mut mv, &mut vv, Some((rig, r_off)), lr, bc1, bc2) {
                let n = w.len().min(gr.len()).min(mv.len()).min(vv.len());
                let rl = rig.len();
                for i in 0..n {
                    let rn = if r_off + i < rl { (rig[r_off + i] as f64) / 255.0 } else { 0.0 };
                    let gv = f64::from_bits(gr[i] as u64);
                    let mn = b1 * f64::from_bits(mv[i] as u64) + (1.0 - b1) * gv;
                    let vn = b2 * f64::from_bits(vv[i] as u64) + (1.0 - b2) * gv * gv;
                    mv[i] = mn.to_bits() as i64;
                    vv[i] = vn.to_bits() as i64;
                    let cur = f64::from_bits(w[i] as u64);
                    let lr_eff = lr * (1.0 - 0.9 * rn);
                    let dw = (-lr_eff * wd) * cur - lr_eff * (mn / bc1) / ((vn / bc2).sqrt() + 1e-8);
                    w[i] = (cur + dw).to_bits() as i64;
                }
            }
        }
        restore_scalars(&mut tbl, w_h, w);
        restore_scalars(&mut tbl, mv_h, mv);
        restore_scalars(&mut tbl, vv_h, vv);
    });
}
