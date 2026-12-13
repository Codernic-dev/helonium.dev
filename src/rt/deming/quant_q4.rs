// SPDX-License-Identifier: Apache-2.0

use super::tensor_ops::{alloc_tensor, get_tensor, TensorData};
use crate::rt::bytes_store::{alloc_bytes_buf, read_bytes_buf};
use crate::rt::store::{vecs, VecStore};

const Q_BLOCK: usize = 32;

pub fn quant_q4_pack(tensor_h: u64) -> u64 {
    let t = get_tensor(tensor_h).unwrap_or(TensorData { rows: 0, cols: 0, data: Vec::new() });
    let blocks = t.data.len().div_ceil(Q_BLOCK);
    let mut out = Vec::with_capacity(blocks * 20);
    for chunk in t.data.chunks(Q_BLOCK) {
        let max_abs = chunk.iter().map(|v| v.abs()).fold(0.0f64, f64::max);
        let scale = if max_abs > 1e-12 { (max_abs / 7.0) as f32 } else { 1.0f32 };
        out.extend_from_slice(&scale.to_le_bytes());
        let mut nibbles = [0u8; 16];
        for (i, &val) in chunk.iter().enumerate() {
            let q = ((val / f64::from(scale)).round().clamp(-8.0, 7.0) as i8) + 8;
            let u = (q as u8) & 0x0F;
            if i < Q_BLOCK / 2 {
                nibbles[i] |= u;
            } else {
                nibbles[i - Q_BLOCK / 2] |= u << 4;
            }
        }
        out.extend_from_slice(&nibbles);
    }
    alloc_bytes_buf(out)
}

pub fn quant_q4_dot(q4_bytes_h: u64, x_vec_h: u64) -> f64 {
    let raw = read_bytes_buf(q4_bytes_h);
    let x_vals: Vec<f64> = {
        let g = vecs().lock();
        match g.get(x_vec_h as usize) {
            Some(VecStore::Scalars(s)) => s.iter().map(|&b| f64::from_bits(b as u64)).collect(),
            _ => return 0.0,
        }
    };
    let blocks = raw.len() / 20;
    let mut acc = 0.0f64;
    for b in 0..blocks {
        let blk = &raw[b * 20..(b + 1) * 20];
        let scale = f64::from(f32::from_le_bytes([blk[0], blk[1], blk[2], blk[3]]));
        let base = b * Q_BLOCK;
        let mut blk_sum = 0.0f64;
        for j in 0..16 {
            let byte = blk[4 + j];
            let lo = ((byte & 0x0F) as i32 - 8) as f64;
            let hi = (((byte >> 4) & 0x0F) as i32 - 8) as f64;
            if base + j < x_vals.len() { blk_sum += lo * x_vals[base + j]; }
            if base + 16 + j < x_vals.len() { blk_sum += hi * x_vals[base + 16 + j]; }
        }
        acc += blk_sum * scale;
    }
    acc
}

pub fn quant_q6_pack(tensor_h: u64) -> u64 {
    let t = get_tensor(tensor_h).unwrap_or(TensorData { rows: 0, cols: 0, data: Vec::new() });
    let blocks = t.data.len().div_ceil(Q_BLOCK);
    let mut out = Vec::with_capacity(blocks * 28);
    for chunk in t.data.chunks(Q_BLOCK) {
        let max_abs = chunk.iter().map(|v| v.abs()).fold(0.0f64, f64::max);
        let scale = if max_abs > 1e-12 { (max_abs / 31.0) as f32 } else { 1.0f32 };
        out.extend_from_slice(&scale.to_le_bytes());
        let mut lo = [0u8; 16];
        let mut hi = [0u8; 8];
        for (i, &val) in chunk.iter().enumerate() {
            let q = ((val / f64::from(scale)).round().clamp(-32.0, 31.0) as i8) + 32;
            let u = (q as u8) & 0x3F;
            lo[i / 2] |= (u & 0x0F) << ((i & 1) * 4);
            hi[i / 4] |= ((u >> 4) & 0x03) << ((i & 3) * 2);
        }
        out.extend_from_slice(&lo);
        out.extend_from_slice(&hi);
    }
    alloc_bytes_buf(out)
}

pub fn quant_q6_dequant(q6_bytes_h: u64, rows: i64, cols: i64) -> u64 {
    let raw = read_bytes_buf(q6_bytes_h);
    let r = rows.max(0) as usize;
    let c = cols.max(0) as usize;
    let total = r * c;
    let mut data = Vec::with_capacity(total);
    for blk in raw.as_chunks::<28>().0 {
        let scale = f64::from(f32::from_le_bytes([blk[0], blk[1], blk[2], blk[3]]));
        let lo = &blk[4..20];
        let hi = &blk[20..28];
        for i in 0..Q_BLOCK {
            if data.len() >= total { break; }
            let l = (lo[i / 2] >> ((i & 1) * 4)) & 0x0F;
            let h = (hi[i / 4] >> ((i & 3) * 2)) & 0x03;
            let signed = ((l | (h << 4)) as i32) - 32;
            data.push((signed as f64) * scale);
        }
    }
    while data.len() < total { data.push(0.0); }
    alloc_tensor(TensorData { rows: r, cols: c, data })
}
