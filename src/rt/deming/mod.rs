// SPDX-License-Identifier: Apache-2.0

pub mod autodiff;
pub mod autodiff_backprop;
pub mod act_rope_rt;
pub mod batch_rt;
pub mod batch_rt_ext;
pub mod checkpoint_dmg;
pub mod grpo;
pub mod head_retrain_rt;
pub mod gpu_session_rt;
pub mod kv_prefix;
pub mod mha_rt;
pub mod nn_ops_rt;
pub mod optimizers;
pub mod par_chunks;
pub mod par_pool;
pub mod pdca_loop;
pub mod quant_i8;
pub mod quant_q4;
pub mod simd_rt;
pub mod tensor_blas;
pub mod tensor_ops;
pub mod vec_math;

use crate::rt::ffi::{read_arg, slice_to_str, write_ret};
use crate::rt::store::alloc_rt_str;
use crate::rt::RtOp;

pub fn dispatch(op: u64, args_ptr: usize, rets_ptr: usize) -> u64 {
    if let Some(res) = dispatch_simd_batch(op, args_ptr) { return res; }
    if let Some(res) = dispatch_simd_ext(op, args_ptr) { return res; }
    if let Some(res) = dispatch_simd_and_tensor(op, args_ptr) { return res; }
    if let Some(res) = dispatch_tape(op, args_ptr) { return res; }
    if let Some(res) = dispatch_pdca_and_io(op, args_ptr, rets_ptr) { return res; }
    grpo::dispatch_wave_c(op, args_ptr, rets_ptr).unwrap_or(0)
}

fn dispatch_simd_batch(op: u64, a: usize) -> Option<u64> {
    if op == RtOp::SimdBytesPushF32Vec as u64 {
        batch_rt::simd_bytes_push_f32_vec(read_arg(a, 0), read_arg(a, 1));
        return Some(0);
    }
    if op == RtOp::SimdBytesReadF32Vec as u64 {
        return Some(batch_rt::simd_bytes_read_f32_vec(
            read_arg(a, 0), read_arg(a, 1), read_arg(a, 2) as i64, read_arg(a, 3) as i64,
        ));
    }
    if op == RtOp::SimdAdamwF64 as u64 {
        batch_rt::simd_adamw_f64(
            read_arg(a, 0), read_arg(a, 1), read_arg(a, 2), read_arg(a, 3),
            f64::from_bits(read_arg(a, 4)), read_arg(a, 5) as i64,
        );
        return Some(0);
    }
    if op == RtOp::SimdRetrainAdamwF64 as u64 {
        batch_rt::simd_retrain_adamw_f64(
            read_arg(a, 0), read_arg(a, 1), read_arg(a, 2), read_arg(a, 3), read_arg(a, 4), read_arg(a, 5),
        );
        return Some(0);
    }
    None
}

fn dispatch_simd_ext(op: u64, a: usize) -> Option<u64> {
    if op == RtOp::SimdSliceF64 as u64 {
        return Some(batch_rt_ext::simd_slice_f64(read_arg(a, 0), read_arg(a, 1) as i64, read_arg(a, 2) as i64));
    }
    if op == RtOp::SimdFillRetrainGrad as u64 {
        batch_rt_ext::simd_fill_retrain_grad(
            read_arg(a, 0), read_arg(a, 1), read_arg(a, 2), read_arg(a, 3), read_arg(a, 4) as i64, read_arg(a, 5),
        );
        return Some(0);
    }
    if op == RtOp::SimdPushRigidity as u64 {
        batch_rt_ext::simd_push_rigidity(read_arg(a, 0), read_arg(a, 1), read_arg(a, 2), read_arg(a, 3) != 0);
        return Some(0);
    }
    if op == RtOp::SimdAccumDwOuter as u64 {
        batch_rt_ext::simd_accum_dw_outer(
            read_arg(a, 0), read_arg(a, 1), read_arg(a, 2),
            read_arg(a, 3) as i64, read_arg(a, 4) as i64, read_arg(a, 5) as i64, read_arg(a, 6) as i64,
        );
        return Some(0);
    }
    if op == RtOp::SimdZerosF64 as u64 {
        return Some(batch_rt_ext::simd_zeros_f64(read_arg(a, 0) as i64));
    }
    if op == RtOp::SimdTernaryGemmBatch as u64 {
        return Some(batch_rt_ext::simd_ternary_gemm_batch(
            read_arg(a, 0), read_arg(a, 1), f64::from_bits(read_arg(a, 2)),
            read_arg(a, 3) as i64, read_arg(a, 4) as i64, read_arg(a, 5) as i64,
        ));
    }
    nn_ops_rt::dispatch_nn_accel(op, a)
}

fn dispatch_simd_and_tensor(op: u64, a: usize) -> Option<u64> {
    if op == RtOp::SimdDotF64 as u64 {
        return Some(simd_rt::simd_dot_f64(read_arg(a, 0), read_arg(a, 1)).to_bits());
    }
    if op == RtOp::SimdSumF64 as u64 {
        return Some(simd_rt::simd_sum_f64(read_arg(a, 0)).to_bits());
    }
    if op == RtOp::SimdAxpyF64 as u64 {
        simd_rt::simd_axpy_f64(f64::from_bits(read_arg(a, 0)), read_arg(a, 1), read_arg(a, 2));
        return Some(0);
    }
    if op == RtOp::DemingZeros as u64 {
        return Some(tensor_ops::tensor_zeros(read_arg(a, 0) as i64, read_arg(a, 1) as i64));
    }
    if op == RtOp::DemingOnes as u64 {
        return Some(tensor_ops::tensor_ones(read_arg(a, 0) as i64, read_arg(a, 1) as i64));
    }
    if op == RtOp::DemingFromVec as u64 {
        return Some(tensor_ops::tensor_from_vec(read_arg(a, 0), read_arg(a, 1) as i64, read_arg(a, 2) as i64));
    }
    if op == RtOp::DemingRandn as u64 {
        return Some(tensor_ops::tensor_randn(read_arg(a, 0) as i64, read_arg(a, 1) as i64, read_arg(a, 2) as i64));
    }
    dispatch_tensor_methods(op, a)
}

fn dispatch_tensor_methods(op: u64, a: usize) -> Option<u64> {
    if op == RtOp::TensorRows as u64 {
        return Some(tensor_ops::with_tensor(read_arg(a, 0), |t| t.rows as u64).unwrap_or(0));
    }
    if op == RtOp::TensorCols as u64 {
        return Some(tensor_ops::with_tensor(read_arg(a, 0), |t| t.cols as u64).unwrap_or(0));
    }
    if op == RtOp::TensorGet as u64 {
        let (r, c) = (read_arg(a, 1) as usize, read_arg(a, 2) as usize);
        return Some(tensor_ops::with_tensor(read_arg(a, 0), |t| t.data.get(r * t.cols + c).copied().unwrap_or(0.0).to_bits()).unwrap_or(0));
    }
    if op == RtOp::TensorSet as u64 {
        let (r, c) = (read_arg(a, 1) as usize, read_arg(a, 2) as usize);
        let val = f64::from_bits(read_arg(a, 3));
        tensor_ops::with_tensor_mut(read_arg(a, 0), |t| if let Some(s) = t.data.get_mut(r * t.cols + c) { *s = val; });
        return Some(0);
    }
    if op == RtOp::TensorAdd as u64 { return Some(tensor_ops::tensor_add(read_arg(a, 0), read_arg(a, 1))); }
    if op == RtOp::TensorMatmul as u64 { return Some(tensor_ops::tensor_matmul(read_arg(a, 0), read_arg(a, 1))); }
    if op == RtOp::TensorRelu as u64 { return Some(tensor_ops::tensor_relu(read_arg(a, 0))); }
    if op == RtOp::TensorMseLoss as u64 { return Some(tensor_ops::tensor_mse_loss(read_arg(a, 0), read_arg(a, 1)).to_bits()); }
    if op == RtOp::TensorQuantizeI8 as u64 { return Some(quant_i8::quantize_tensor_i8(read_arg(a, 0))); }
    if op == RtOp::TensorDequantizeI8 as u64 {
        return Some(quant_i8::dequantize_tensor_i8(read_arg(a, 0), read_arg(a, 1) as i64, read_arg(a, 2) as i64, f64::from_bits(read_arg(a, 3))));
    }
    if op == RtOp::TensorClone as u64 { return Some(tensor_ops::get_tensor(read_arg(a, 0)).map(tensor_ops::alloc_tensor).unwrap_or(0)); }
    if op == RtOp::DemingTensorFree as u64 { tensor_ops::free_tensor(read_arg(a, 0)); return Some(0); }
    None
}

fn dispatch_tape(op: u64, a: usize) -> Option<u64> {
    if op == RtOp::DemingTapeNew as u64 { return Some(autodiff::tape_new()); }
    if op == RtOp::TapeVar as u64 { return Some(autodiff::tape_var(read_arg(a, 0), read_arg(a, 1)) as u64); }
    if op == RtOp::TapeConst as u64 { return Some(autodiff::tape_const(read_arg(a, 0), read_arg(a, 1)) as u64); }
    if op == RtOp::TapeAdd as u64 { return Some(autodiff::tape_add(read_arg(a, 0), read_arg(a, 1) as i64, read_arg(a, 2) as i64) as u64); }
    if op == RtOp::TapeMatmul as u64 { return Some(autodiff::tape_matmul(read_arg(a, 0), read_arg(a, 1) as i64, read_arg(a, 2) as i64) as u64); }
    if op == RtOp::TapeRelu as u64 { return Some(autodiff::tape_relu(read_arg(a, 0), read_arg(a, 1) as i64) as u64); }
    if op == RtOp::TapeMse as u64 { return Some(autodiff::tape_mse(read_arg(a, 0), read_arg(a, 1) as i64, read_arg(a, 2) as i64) as u64); }
    if op == RtOp::TapeBackward as u64 { return Some(autodiff::tape_backward(read_arg(a, 0), read_arg(a, 1) as i64).to_bits()); }
    if op == RtOp::TapeGrad as u64 { return Some(autodiff::tape_grad(read_arg(a, 0), read_arg(a, 1) as i64)); }
    if op == RtOp::TapeClear as u64 { autodiff::tape_clear(read_arg(a, 0)); return Some(0); }
    None
}

fn dispatch_pdca_and_io(op: u64, a: usize, rets: usize) -> Option<u64> {
    if op == RtOp::DemingAdamwStep as u64 {
        optimizers::deming_adamw_step(read_arg(a, 0), read_arg(a, 1), read_arg(a, 2), read_arg(a, 3), f64::from_bits(read_arg(a, 4)), read_arg(a, 5) as i64);
        return Some(0);
    }
    if op == RtOp::DemingPdcaNew as u64 { return Some(pdca_loop::pdca_new(f64::from_bits(read_arg(a, 0)))); }
    if op == RtOp::PdcaPlanSnapshot as u64 { pdca_loop::pdca_plan_snapshot(read_arg(a, 0), read_arg(a, 1)); return Some(0); }
    if op == RtOp::PdcaCheckAndAct as u64 { return Some(u64::from(pdca_loop::pdca_check_and_act(read_arg(a, 0), read_arg(a, 1), f64::from_bits(read_arg(a, 2))))); }
    if op == RtOp::PdcaBestLoss as u64 { return Some(pdca_loop::pdca_best_loss(read_arg(a, 0)).to_bits()); }
    if op == RtOp::PdcaRollbacks as u64 { return Some(pdca_loop::pdca_rollbacks(read_arg(a, 0)) as u64); }
    if op == RtOp::DemingSaveDmg as u64 {
        let p = slice_to_str(read_arg(a, 0), read_arg(a, 1));
        return Some(u64::from(checkpoint_dmg::deming_save_dmg(p, read_arg(a, 2))));
    }
    if op == RtOp::DemingLoadDmg as u64 {
        let p = slice_to_str(read_arg(a, 0), read_arg(a, 1));
        match checkpoint_dmg::deming_load_dmg(p) {
            Ok(th) => { write_ret(rets, 0, 1); write_ret(rets, 1, th); }
            Err(e) => { let (pt, len) = alloc_rt_str(e); write_ret(rets, 0, 0); write_ret(rets, 1, pt); write_ret(rets, 2, len); }
        }
        return Some(0);
    }
    None
}
