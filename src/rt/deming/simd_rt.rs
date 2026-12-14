// SPDX-License-Identifier: Apache-2.0

use crate::rt::store::{vecs, VecStore};

pub fn simd_dot_f64(h1: u64, h2: u64) -> f64 {
    let g = vecs().lock();
    let (v1, v2) = match (g.get(h1 as usize), g.get(h2 as usize)) {
        (Some(VecStore::Scalars(a)), Some(VecStore::Scalars(b))) => (a, b),
        _ => return 0.0,
    };
    let len = v1.len().min(v2.len());
    let mut acc0 = 0.0f64;
    let mut acc1 = 0.0f64;
    let chunks = len / 2;
    for i in 0..chunks {
        let idx = i * 2;
        let x0 = f64::from_bits(v1[idx] as u64);
        let y0 = f64::from_bits(v2[idx] as u64);
        let x1 = f64::from_bits(v1[idx + 1] as u64);
        let y1 = f64::from_bits(v2[idx + 1] as u64);
        acc0 += x0 * y0;
        acc1 += x1 * y1;
    }
    for i in (chunks * 2)..len {
        let x = f64::from_bits(v1[i] as u64);
        let y = f64::from_bits(v2[i] as u64);
        acc0 += x * y;
    }
    acc0 + acc1
}

pub fn simd_sum_f64(h: u64) -> f64 {
    let g = vecs().lock();
    let v = match g.get(h as usize) {
        Some(VecStore::Scalars(a)) => a,
        _ => return 0.0,
    };
    let mut acc0 = 0.0f64;
    let mut acc1 = 0.0f64;
    let chunks = v.len() / 2;
    for i in 0..chunks {
        let idx = i * 2;
        acc0 += f64::from_bits(v[idx] as u64);
        acc1 += f64::from_bits(v[idx + 1] as u64);
    }
    for item in v.iter().skip(chunks * 2) {
        acc0 += f64::from_bits(*item as u64);
    }
    acc0 + acc1
}

pub fn simd_axpy_f64(alpha: f64, h_x: u64, h_y: u64) {
    if h_x == h_y { return; }
    let mut g = vecs().lock();
    if !matches!(g.get(h_x as usize), Some(VecStore::Scalars(_))) {
        return;
    }
    let mut y_vals = super::batch_rt::take_scalars(&mut g, h_y);
    if let Some(VecStore::Scalars(x_slice)) = g.get(h_x as usize) {
        let len = x_slice.len().min(y_vals.len());
        super::par_chunks::par_chunks_mut(&mut y_vals[..len], 1, 16_384, |s, out| {
            for (xi_raw, o) in x_slice[s..s + out.len()].iter().zip(out.iter_mut()) {
                let xi = f64::from_bits(*xi_raw as u64);
                let yi = f64::from_bits(*o as u64);
                *o = (alpha * xi + yi).to_bits() as i64;
            }
        });
    }
    super::batch_rt::restore_scalars(&mut g, h_y, y_vals);
}
