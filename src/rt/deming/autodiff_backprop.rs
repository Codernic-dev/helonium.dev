// SPDX-License-Identifier: Apache-2.0

use super::autodiff::{TapeNode, TapeOp};
use super::tensor_ops::TensorData;

pub fn execute_backward_pass(nodes: &mut [TapeNode], l_idx: usize) {
    for n in nodes.iter_mut() {
        n.grad = Some(TensorData { rows: n.val.rows, cols: n.val.cols, data: vec![0.0; n.val.data.len()] });
    }
    if let Some(ref mut lg) = nodes[l_idx].grad {
        if !lg.data.is_empty() { lg.data[0] = 1.0; }
    }
    for i in (0..=l_idx).rev() {
        let grad_i = nodes[i].grad.clone().unwrap_or(TensorData { rows: 0, cols: 0, data: Vec::new() });
        match nodes[i].op {
            TapeOp::Add { lhs, rhs } => backprop_add(nodes, lhs, rhs, &grad_i),
            TapeOp::Matmul { lhs, rhs } => backprop_matmul(nodes, lhs, rhs, &grad_i),
            TapeOp::Relu { src } => backprop_relu(nodes, src, &grad_i),
            TapeOp::Mse { pred, target } => backprop_mse(nodes, pred, target, &grad_i),
            TapeOp::Var | TapeOp::Const => {}
        }
    }
}

fn accum_grad(node: &mut TapeNode, g_data: &[f64]) {
    if let Some(ref mut n_grad) = node.grad {
        if n_grad.data.len() == g_data.len() {
            for (dst, src) in n_grad.data.iter_mut().zip(g_data) { *dst += src; }
        } else if n_grad.data.len() == node.val.cols && !g_data.is_empty() {
            let cols = node.val.cols;
            for (idx, &src) in g_data.iter().enumerate() { n_grad.data[idx % cols] += src; }
        }
    }
}

fn backprop_add(nodes: &mut [TapeNode], lhs: usize, rhs: usize, grad: &TensorData) {
    accum_grad(&mut nodes[lhs], &grad.data);
    accum_grad(&mut nodes[rhs], &grad.data);
}

fn backprop_matmul(nodes: &mut [TapeNode], lhs: usize, rhs: usize, grad: &TensorData) {
    let b_val = nodes[rhs].val.clone();
    let a_val = nodes[lhs].val.clone();
    let (m, k, n) = (a_val.rows, a_val.cols, b_val.cols);
    let mut da = vec![0.0; m * k];
    for i in 0..m {
        for p in 0..k {
            for j in 0..n { da[i * k + p] += grad.data[i * n + j] * b_val.data[p * n + j]; }
        }
    }
    let mut db = vec![0.0; k * n];
    for p in 0..k {
        for j in 0..n {
            for i in 0..m { db[p * n + j] += a_val.data[i * k + p] * grad.data[i * n + j]; }
        }
    }
    accum_grad(&mut nodes[lhs], &da);
    accum_grad(&mut nodes[rhs], &db);
}

fn backprop_relu(nodes: &mut [TapeNode], src: usize, grad: &TensorData) {
    let s_val = &nodes[src].val;
    let mut ds = Vec::with_capacity(grad.data.len());
    for (idx, &g) in grad.data.iter().enumerate() {
        let v = s_val.data.get(idx).copied().unwrap_or(0.0);
        ds.push(if v > 0.0 { g } else { 0.0 });
    }
    accum_grad(&mut nodes[src], &ds);
}

fn backprop_mse(nodes: &mut [TapeNode], pred: usize, target: usize, grad: &TensorData) {
    let p_val = &nodes[pred].val;
    let t_val = &nodes[target].val;
    let n = p_val.data.len() as f64;
    let g0 = grad.data.first().copied().unwrap_or(1.0);
    let mut dp = Vec::with_capacity(p_val.data.len());
    for (&p, &t) in p_val.data.iter().zip(&t_val.data) {
        dp.push((2.0 / n) * (p - t) * g0);
    }
    accum_grad(&mut nodes[pred], &dp);
}
