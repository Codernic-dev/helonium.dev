// SPDX-License-Identifier: Apache-2.0

use std::sync::{Mutex, OnceLock};
use super::tensor_ops::{alloc_tensor, get_tensor, TensorData};
use super::autodiff_backprop::execute_backward_pass;

#[derive(Clone, Debug)]
pub enum TapeOp {
    Var,
    Const,
    Add { lhs: usize, rhs: usize },
    Matmul { lhs: usize, rhs: usize },
    Relu { src: usize },
    Mse { pred: usize, target: usize },
}

#[derive(Clone, Debug)]
pub struct TapeNode {
    pub op: TapeOp,
    pub val: TensorData,
    pub grad: Option<TensorData>,
}

#[derive(Clone, Debug, Default)]
pub struct TapeData {
    pub nodes: Vec<TapeNode>,
}

static TAPE_TABLE: OnceLock<Mutex<Vec<Option<TapeData>>>> = OnceLock::new();

fn table() -> &'static Mutex<Vec<Option<TapeData>>> {
    TAPE_TABLE.get_or_init(|| {
        let mut v = Vec::with_capacity(32);
        v.push(None);
        Mutex::new(v)
    })
}

pub fn alloc_tape(tape: TapeData) -> u64 {
    let mut g = table().lock().unwrap_or_else(|e| e.into_inner());
    let id = g.len() as u64;
    g.push(Some(tape));
    id
}

pub fn tape_new() -> u64 {
    alloc_tape(TapeData::default())
}

pub fn tape_var(tape_h: u64, tensor_h: u64) -> i64 {
    let t = get_tensor(tensor_h).unwrap_or(TensorData { rows: 0, cols: 0, data: Vec::new() });
    let mut g = table().lock().unwrap_or_else(|e| e.into_inner());
    if let Some(Some(tape)) = g.get_mut(tape_h as usize) {
        let id = tape.nodes.len() as i64;
        tape.nodes.push(TapeNode { op: TapeOp::Var, val: t, grad: None });
        id
    } else {
        -1
    }
}

pub fn tape_const(tape_h: u64, tensor_h: u64) -> i64 {
    let t = get_tensor(tensor_h).unwrap_or(TensorData { rows: 0, cols: 0, data: Vec::new() });
    let mut g = table().lock().unwrap_or_else(|e| e.into_inner());
    if let Some(Some(tape)) = g.get_mut(tape_h as usize) {
        let id = tape.nodes.len() as i64;
        tape.nodes.push(TapeNode { op: TapeOp::Const, val: t, grad: None });
        id
    } else {
        -1
    }
}

pub fn tape_add(tape_h: u64, a: i64, b: i64) -> i64 {
    let mut g = table().lock().unwrap_or_else(|e| e.into_inner());
    let Some(Some(tape)) = g.get_mut(tape_h as usize) else { return -1; };
    let (ai, bi) = (a as usize, b as usize);
    let val = add_tensor_data(&tape.nodes[ai].val, &tape.nodes[bi].val);
    let id = tape.nodes.len() as i64;
    tape.nodes.push(TapeNode { op: TapeOp::Add { lhs: ai, rhs: bi }, val, grad: None });
    id
}

pub fn tape_matmul(tape_h: u64, a: i64, b: i64) -> i64 {
    let mut g = table().lock().unwrap_or_else(|e| e.into_inner());
    let Some(Some(tape)) = g.get_mut(tape_h as usize) else { return -1; };
    let (ai, bi) = (a as usize, b as usize);
    let val = matmul_tensor_data(&tape.nodes[ai].val, &tape.nodes[bi].val);
    let id = tape.nodes.len() as i64;
    tape.nodes.push(TapeNode { op: TapeOp::Matmul { lhs: ai, rhs: bi }, val, grad: None });
    id
}

pub fn tape_relu(tape_h: u64, src: i64) -> i64 {
    let mut g = table().lock().unwrap_or_else(|e| e.into_inner());
    let Some(Some(tape)) = g.get_mut(tape_h as usize) else { return -1; };
    let si = src as usize;
    let val = relu_tensor_data(&tape.nodes[si].val);
    let id = tape.nodes.len() as i64;
    tape.nodes.push(TapeNode { op: TapeOp::Relu { src: si }, val, grad: None });
    id
}

pub fn tape_mse(tape_h: u64, pred: i64, target: i64) -> i64 {
    let mut g = table().lock().unwrap_or_else(|e| e.into_inner());
    let Some(Some(tape)) = g.get_mut(tape_h as usize) else { return -1; };
    let (pi, ti) = (pred as usize, target as usize);
    let loss = mse_tensor_data(&tape.nodes[pi].val, &tape.nodes[ti].val);
    let val = TensorData { rows: 1, cols: 1, data: vec![loss] };
    let id = tape.nodes.len() as i64;
    tape.nodes.push(TapeNode { op: TapeOp::Mse { pred: pi, target: ti }, val, grad: None });
    id
}

fn add_tensor_data(a: &TensorData, b: &TensorData) -> TensorData {
    let (mut rows, mut cols) = (a.rows.max(b.rows), a.cols.max(b.cols));
    if rows == 0 { rows = 1; }
    if cols == 0 { cols = 1; }
    let len = rows * cols;
    let mut data = Vec::with_capacity(len);
    for i in 0..len {
        let va = if a.data.len() == 1 { a.data[0] } else if a.data.len() == b.cols { a.data[i % a.data.len()] } else { a.data.get(i).copied().unwrap_or(0.0) };
        let vb = if b.data.len() == 1 { b.data[0] } else if b.data.len() == a.cols { b.data[i % b.data.len()] } else { b.data.get(i).copied().unwrap_or(0.0) };
        data.push(va + vb);
    }
    TensorData { rows, cols, data }
}

fn matmul_tensor_data(a: &TensorData, b: &TensorData) -> TensorData {
    let (m, k, n) = (a.rows, a.cols, b.cols);
    let mut data = vec![0.0; m * n];
    super::tensor_blas::dgemm_accel(&a.data, &b.data, &mut data, m, k, n);
    TensorData { rows: m, cols: n, data }
}

fn relu_tensor_data(a: &TensorData) -> TensorData {
    let data = a.data.iter().map(|&x| if x > 0.0 { x } else { 0.0 }).collect();
    TensorData { rows: a.rows, cols: a.cols, data }
}

fn mse_tensor_data(pred: &TensorData, target: &TensorData) -> f64 {
    let len = pred.data.len().min(target.data.len());
    if len == 0 { return 0.0; }
    let s: f64 = pred.data.iter().zip(&target.data).map(|(&p, &t)| (p - t) * (p - t)).sum();
    s / (len as f64)
}

pub fn tape_backward(tape_h: u64, loss_node: i64) -> f64 {
    let mut g = table().lock().unwrap_or_else(|e| e.into_inner());
    let Some(Some(tape)) = g.get_mut(tape_h as usize) else { return 0.0; };
    let l_idx = loss_node as usize;
    if l_idx >= tape.nodes.len() { return 0.0; }
    let loss_val = tape.nodes[l_idx].val.data.first().copied().unwrap_or(0.0);
    execute_backward_pass(&mut tape.nodes, l_idx);
    loss_val
}

pub fn tape_grad(tape_h: u64, var_node: i64) -> u64 {
    let g = table().lock().unwrap_or_else(|e| e.into_inner());
    let Some(Some(tape)) = g.get(tape_h as usize) else { return 0; };
    let vi = var_node as usize;
    if let Some(node) = tape.nodes.get(vi) {
        if let Some(ref gr) = node.grad {
            return alloc_tensor(gr.clone());
        }
    }
    alloc_tensor(TensorData { rows: 0, cols: 0, data: Vec::new() })
}

pub fn tape_clear(tape_h: u64) {
    let mut g = table().lock().unwrap_or_else(|e| e.into_inner());
    if let Some(Some(tape)) = g.get_mut(tape_h as usize) {
        tape.nodes.clear();
    }
}
