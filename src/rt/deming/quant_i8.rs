// SPDX-License-Identifier: Apache-2.0

use super::tensor_ops::{alloc_tensor, get_tensor, TensorData};
use crate::rt::bytes_store::{alloc_bytes_buf, read_bytes_buf};

pub fn quantize_tensor_i8(tensor_h: u64) -> u64 {
    let t = get_tensor(tensor_h).unwrap_or(TensorData { rows: 0, cols: 0, data: Vec::new() });
    let max_abs = t.data.iter().map(|x| x.abs()).fold(0.0f64, f64::max);
    let scale = if max_abs > 1e-12 { max_abs / 127.0 } else { 1.0 };
    let mut bytes = Vec::with_capacity(t.data.len());
    for &x in &t.data {
        let q = (x / scale).round().clamp(-128.0, 127.0) as i8;
        bytes.push(q as u8);
    }
    alloc_bytes_buf(bytes)
}

pub fn dequantize_tensor_i8(bytes_h: u64, rows: i64, cols: i64, scale: f64) -> u64 {
    let raw = read_bytes_buf(bytes_h);
    let r = rows.max(0) as usize;
    let c = cols.max(0) as usize;
    let expected = r * c;
    let eff_scale = if scale.abs() < 1e-12 { 1.0 } else { scale };
    let mut data = Vec::with_capacity(expected);
    for &b in raw.iter().take(expected) {
        let val = (b as i8 as f64) * eff_scale;
        data.push(val);
    }
    while data.len() < expected {
        data.push(0.0);
    }
    alloc_tensor(TensorData { rows: r, cols: c, data })
}
