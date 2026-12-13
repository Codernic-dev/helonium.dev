// SPDX-License-Identifier: Apache-2.0

use super::batch_rt::{restore_scalars, take_scalars};
use super::{kv_prefix, quant_q4};
use crate::rt::ffi::{read_arg, slice_to_str, write_ret};
use crate::rt::store::{alloc_rt_str, create_scalar_vec, vecs, VecStore};
use crate::rt::RtOp;

fn read_f64_vec(h: u64) -> Vec<f64> {
    let g = vecs().lock();
    match g.get(h as usize) {
        Some(VecStore::Scalars(s)) => s.iter().map(|&b| f64::from_bits(b as u64)).collect(),
        _ => Vec::new(),
    }
}

fn alloc_f64_vec(vals: Vec<f64>) -> u64 {
    create_scalar_vec(vals.into_iter().map(|v| v.to_bits() as i64).collect())
}

pub fn grpo_advantages(rewards_h: u64) -> u64 {
    let r = read_f64_vec(rewards_h);
    if r.is_empty() { return alloc_f64_vec(Vec::new()); }
    let n = r.len() as f64;
    let mean = r.iter().sum::<f64>() / n;
    let var = r.iter().map(|&x| (x - mean) * (x - mean)).sum::<f64>() / n;
    let std = var.sqrt() + 1e-8;
    alloc_f64_vec(r.into_iter().map(|x| (x - mean) / std).collect())
}

pub fn pppo_prefix_weights(logp_cur_h: u64, logp_ref_h: u64, clip_eps: f64, kl_beta: f64) -> u64 {
    let cur = read_f64_vec(logp_cur_h);
    let rref = read_f64_vec(logp_ref_h);
    let len = cur.len().min(rref.len());
    let eps = clip_eps.abs().max(1e-4);
    let mut out = Vec::with_capacity(len);
    for i in 0..len {
        let diff = (cur[i] - rref[i]).clamp(-10.0, 10.0);
        let ratio = diff.exp();
        let clipped = ratio.clamp(1.0 - eps, 1.0 + eps);
        let kl_pen = kl_beta * diff.abs();
        out.push(clipped - kl_pen);
    }
    alloc_f64_vec(out)
}

pub fn grpo_step(logits_h: u64, rewards_h: u64, ref_logits_h: u64, lr: f64) -> f64 {
    let rewards = read_f64_vec(rewards_h);
    let ref_logits = read_f64_vec(ref_logits_h);
    let mut tbl = vecs().lock();
    let mut logits = take_scalars(&mut tbl, logits_h);
    let n = logits.len().min(rewards.len());
    if n == 0 {
        restore_scalars(&mut tbl, logits_h, logits);
        return 0.0;
    }
    let nf = rewards[..n].len() as f64;
    let mean = rewards[..n].iter().sum::<f64>() / nf;
    let var = rewards[..n].iter().map(|&x| (x - mean) * (x - mean)).sum::<f64>() / nf;
    let std = var.sqrt() + 1e-8;
    let mut step_norm = 0.0f64;
    for (i, &r_val) in rewards[..n].iter().enumerate() {
        let adv = (r_val - mean) / std;
        let cur = f64::from_bits(logits[i] as u64);
        let rref = ref_logits.get(i).copied().unwrap_or(cur);
        let kl_grad = 0.01 * (cur - rref);
        let delta = lr * (adv - kl_grad);
        step_norm += delta * delta;
        logits[i] = (cur + delta).to_bits() as i64;
    }
    restore_scalars(&mut tbl, logits_h, logits);
    (step_norm / (n as f64)).sqrt()
}

pub fn dispatch_wave_c(op: u64, a: usize, rets: usize) -> Option<u64> {
    let arg = |i: usize| read_arg(a, i);
    match op {
        x if x == RtOp::DemingQuantQ4Pack as u64 => Some(quant_q4::quant_q4_pack(arg(0))),
        x if x == RtOp::DemingQuantQ4Dot as u64 => Some(quant_q4::quant_q4_dot(arg(0), arg(1)).to_bits()),
        x if x == RtOp::DemingQuantQ6Pack as u64 => Some(quant_q4::quant_q6_pack(arg(0))),
        x if x == RtOp::DemingQuantQ6Dequant as u64 => Some(quant_q4::quant_q6_dequant(arg(0), arg(1) as i64, arg(2) as i64)),
        x if x == RtOp::KvPrefixNew as u64 => Some(kv_prefix::kv_prefix_new(arg(0) as i64) as u64),
        x if x == RtOp::KvPrefixPut as u64 => {
            let key = slice_to_str(arg(1), arg(2));
            let (p, l) = alloc_rt_str(kv_prefix::kv_prefix_put(arg(0) as i64, key, arg(3)));
            write_ret(rets, 0, p);
            write_ret(rets, 1, l);
            Some(0)
        }
        x if x == RtOp::KvPrefixGet as u64 => Some(kv_prefix::kv_prefix_get(arg(0) as i64, slice_to_str(arg(1), arg(2)))),
        x if x == RtOp::KvPrefixStats as u64 => Some(kv_prefix::kv_prefix_stats(arg(0) as i64)),
        x if x == RtOp::DemingGrpoAdvantages as u64 => Some(grpo_advantages(arg(0))),
        x if x == RtOp::DemingPppoPrefixWeights as u64 => Some(pppo_prefix_weights(arg(0), arg(1), f64::from_bits(arg(2)), f64::from_bits(arg(3)))),
        x if x == RtOp::DemingGrpoStep as u64 => Some(grpo_step(arg(0), arg(1), arg(2), f64::from_bits(arg(3))).to_bits()),
        _ => None,
    }
}
