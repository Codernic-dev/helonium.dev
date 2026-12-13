// SPDX-License-Identifier: Apache-2.0

use std::sync::OnceLock;
use crate::rt::spin::SpinMutex;

#[derive(Clone, Debug, PartialEq)]
pub struct TensorData {
    pub rows: usize,
    pub cols: usize,
    pub data: Vec<f64>,
}

struct TensorArena {
    slots: Vec<Option<TensorData>>,
    free: Vec<usize>,
}

static TENSOR_TABLE: OnceLock<SpinMutex<TensorArena>> = OnceLock::new();

fn table() -> &'static SpinMutex<TensorArena> {
    TENSOR_TABLE.get_or_init(|| {
        let mut slots = Vec::with_capacity(64);
        slots.push(None);
        SpinMutex::new(TensorArena { slots, free: Vec::new() })
    })
}

pub fn alloc_tensor(t: TensorData) -> u64 {
    if !crate::rt::plugin_sandbox::charge_memory(t.data.len().saturating_mul(8)) { return 0; }
    let mut g = table().lock();
    while let Some(idx) = g.free.pop() {
        if idx > 0 && idx < g.slots.len() && g.slots[idx].is_none() {
            g.slots[idx] = Some(t);
            return idx as u64;
        }
    }
    let id = g.slots.len() as u64;
    g.slots.push(Some(t));
    id
}

pub fn get_tensor(h: u64) -> Option<TensorData> {
    let g = table().lock();
    g.slots.get(h as usize).and_then(|opt| opt.clone())
}

pub fn with_tensor<R>(h: u64, f: impl FnOnce(&TensorData) -> R) -> Option<R> {
    let g = table().lock();
    g.slots.get(h as usize).and_then(|opt| opt.as_ref().map(f))
}

pub fn with_tensor_mut<R>(h: u64, f: impl FnOnce(&mut TensorData) -> R) -> Option<R> {
    let mut g = table().lock();
    g.slots.get_mut(h as usize).and_then(|opt| opt.as_mut().map(f))
}

pub fn set_tensor(h: u64, t: TensorData) {
    let mut g = table().lock();
    if let Some(slot) = g.slots.get_mut(h as usize) {
        *slot = Some(t);
    }
}

pub fn free_tensor(h: u64) {
    if h == 0 { return; }
    let mut g = table().lock();
    let idx = h as usize;
    if let Some(slot) = g.slots.get_mut(idx) {
        if slot.is_some() {
            *slot = None;
            g.free.push(idx);
        }
    }
}

pub fn tensor_zeros(rows: i64, cols: i64) -> u64 {
    let (r, c) = (rows.max(0) as usize, cols.max(0) as usize);
    let n = r.saturating_mul(c);
    if !crate::rt::plugin_sandbox::charge_memory(n.saturating_mul(8)) { return 0; }
    alloc_tensor(TensorData { rows: r, cols: c, data: vec![0.0; n] })
}

pub fn tensor_ones(rows: i64, cols: i64) -> u64 {
    let (r, c) = (rows.max(0) as usize, cols.max(0) as usize);
    let n = r.saturating_mul(c);
    if !crate::rt::plugin_sandbox::charge_memory(n.saturating_mul(8)) { return 0; }
    alloc_tensor(TensorData { rows: r, cols: c, data: vec![1.0; n] })
}

pub fn tensor_from_vec(vec_handle: u64, rows: i64, cols: i64) -> u64 {
    let r = rows.max(0) as usize;
    let c = cols.max(0) as usize;
    let expected = r * c;
    let raw = crate::rt::store::read_scalar_vec(vec_handle);
    let mut data = Vec::with_capacity(expected);
    for val in raw.into_iter().take(expected) {
        data.push(f64::from_bits(val as u64));
    }
    while data.len() < expected {
        data.push(0.0);
    }
    alloc_tensor(TensorData { rows: r, cols: c, data })
}

pub fn tensor_randn(rows: i64, cols: i64, seed: i64) -> u64 {
    let (r, c) = (rows.max(0) as usize, cols.max(0) as usize);
    let total = r.saturating_mul(c);
    if !crate::rt::plugin_sandbox::charge_memory(total.saturating_mul(8))
        || crate::rt::plugin_sandbox::tick_fuel(1 + total as i64 / 64) == 0 {
        return 0;
    }
    let mut state = if seed == 0 { 0x517cc1b727220a95u64 } else { seed as u64 };
    let mut data = Vec::with_capacity(total);
    while data.len() < total {
        let (z0, z1) = box_muller_pair(&mut state);
        data.push(z0);
        if data.len() < total { data.push(z1); }
    }
    alloc_tensor(TensorData { rows: r, cols: c, data })
}

fn next_uniform(state: &mut u64) -> f64 {
    let mut x = *state;
    x ^= x << 13;
    x ^= x >> 7;
    x ^= x << 17;
    *state = x;
    ((x >> 11) as f64 + 1.0) / 9007199254740993.0
}

fn box_muller_pair(state: &mut u64) -> (f64, f64) {
    let u1 = next_uniform(state).clamp(1e-12, 1.0);
    let u2 = next_uniform(state);
    let r = (-2.0 * u1.ln()).sqrt();
    let theta = std::f64::consts::TAU * u2;
    (r * theta.cos(), r * theta.sin())
}

pub fn tensor_add(a_h: u64, b_h: u64) -> u64 {
    let (rows, cols, out) = {
        let g = table().lock();
        let empty = TensorData { rows: 0, cols: 0, data: Vec::new() };
        let a = g.slots.get(a_h as usize).and_then(|o| o.as_ref()).unwrap_or(&empty);
        let b = g.slots.get(b_h as usize).and_then(|o| o.as_ref()).unwrap_or(&empty);
        let len = a.data.len().min(b.data.len());
        if crate::rt::plugin_sandbox::tick_fuel(1 + len as i64 / 64) == 0 { return 0; }
        let mut out = Vec::with_capacity(len);
        for i in 0..len { out.push(a.data[i] + b.data[i]); }
        (a.rows, a.cols, out)
    };
    alloc_tensor(TensorData { rows, cols, data: out })
}

pub fn tensor_matmul(a_h: u64, b_h: u64) -> u64 {
    let (m, n, out) = {
        let g = table().lock();
        let empty = TensorData { rows: 0, cols: 0, data: Vec::new() };
        let a = g.slots.get(a_h as usize).and_then(|o| o.as_ref()).unwrap_or(&empty);
        let b = g.slots.get(b_h as usize).and_then(|o| o.as_ref()).unwrap_or(&empty);
        let (m, k_dim, n) = (a.rows, a.cols, b.cols);
        let out_elems = m.saturating_mul(n);
        if !crate::rt::plugin_sandbox::charge_memory(out_elems.saturating_mul(8)) { return 0; }
        let mut out = vec![0.0; out_elems];
        if k_dim == b.rows && m > 0 && n > 0 {
            let total_cost = (m as i64).saturating_mul(1 + (k_dim.saturating_mul(n) as i64 / 64));
            if crate::rt::plugin_sandbox::tick_fuel(total_cost) == 0 { return 0; }
            super::tensor_blas::dgemm_accel(&a.data, &b.data, &mut out, m, k_dim, n);
        }
        (m, n, out)
    };
    alloc_tensor(TensorData { rows: m, cols: n, data: out })
}

pub fn tensor_relu(a_h: u64) -> u64 {
    let (rows, cols, out) = {
        let g = table().lock();
        let empty = TensorData { rows: 0, cols: 0, data: Vec::new() };
        let a = g.slots.get(a_h as usize).and_then(|o| o.as_ref()).unwrap_or(&empty);
        if crate::rt::plugin_sandbox::tick_fuel(1 + a.data.len() as i64 / 64) == 0 { return 0; }
        let out = a.data.iter().map(|&x| if x > 0.0 { x } else { 0.0 }).collect();
        (a.rows, a.cols, out)
    };
    alloc_tensor(TensorData { rows, cols, data: out })
}

pub fn tensor_mse_loss(pred_h: u64, target_h: u64) -> f64 {
    let g = table().lock();
    let empty = TensorData { rows: 0, cols: 0, data: Vec::new() };
    let pred = g.slots.get(pred_h as usize).and_then(|o| o.as_ref()).unwrap_or(&empty);
    let target = g.slots.get(target_h as usize).and_then(|o| o.as_ref()).unwrap_or(&empty);
    let len = pred.data.len().min(target.data.len());
    if len == 0 || crate::rt::plugin_sandbox::tick_fuel(1 + len as i64 / 64) == 0 { return 0.0; }
    let sum_sq: f64 = pred.data.iter().zip(&target.data).map(|(&p, &t)| (p - t) * (p - t)).sum();
    sum_sq / (len as f64)
}
