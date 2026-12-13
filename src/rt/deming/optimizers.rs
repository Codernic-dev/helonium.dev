// SPDX-License-Identifier: Apache-2.0

use super::tensor_ops::{get_tensor, set_tensor, TensorData};

pub fn deming_adamw_step(
    param_h: u64,
    grad_h: u64,
    m_h: u64,
    v_h: u64,
    lr: f64,
    step: i64,
) {
    let grad = get_tensor(grad_h).unwrap_or(TensorData { rows: 0, cols: 0, data: Vec::new() });
    let mut m = get_tensor(m_h).unwrap_or(TensorData { rows: 0, cols: 0, data: Vec::new() });
    let mut v = get_tensor(v_h).unwrap_or(TensorData { rows: 0, cols: 0, data: Vec::new() });
    let mut param = get_tensor(param_h).unwrap_or(TensorData { rows: 0, cols: 0, data: Vec::new() });

    let beta1 = 0.9f64;
    let beta2 = 0.999f64;
    let eps = 1e-8f64;
    let weight_decay = 0.01f64;
    let st = (step.max(1)) as i32;
    let bc1 = 1.0 - beta1.powi(st);
    let bc2 = 1.0 - beta2.powi(st);

    let len = param.data.len().min(grad.data.len()).min(m.data.len()).min(v.data.len());
    for i in 0..len {
        let g = grad.data[i];
        param.data[i] *= 1.0 - lr * weight_decay;
        m.data[i] = beta1 * m.data[i] + (1.0 - beta1) * g;
        v.data[i] = beta2 * v.data[i] + (1.0 - beta2) * g * g;
        let m_hat = m.data[i] / bc1;
        let v_hat = v.data[i] / bc2;
        param.data[i] -= lr * m_hat / (v_hat.sqrt() + eps);
    }

    set_tensor(m_h, m);
    set_tensor(v_h, v);
    set_tensor(param_h, param);
}
