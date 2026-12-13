// SPDX-License-Identifier: Apache-2.0

use crate::ast::ExprId;
use crate::intern::Sym;
use crate::ir::IrSimdOp;
use crate::rt::RtOp;
use crate::span::{Diagnostic, Span};

use super::checker_core::FnChecker;
use super::scope_types::{CallKind, ReceiverBorrow};
use super::types::TypeId;

impl<'a> FnChecker<'a> {
    pub(super) fn check_deming_path_calls(
        &mut self,
        eid: ExprId,
        ns: Sym,
        sp: Span,
        mname: &str,
        args: &[ExprId],
    ) -> Option<TypeId> {
        let kw = &self.interner.kw;
        if ns == kw.mod_simd {
            return Some(self.check_simd_call(eid, sp, mname, args));
        }
        if ns == kw.mod_deming {
            return Some(self.check_deming_module_call(eid, sp, mname, args));
        }
        if ns == kw.ty_tape && mname == "new" {
            self.check_args_exact(sp, mname, args, &[]);
            self.out.meta_mut(eid).call = Some(CallKind::Rt { op: RtOp::DemingTapeNew, extra_const0: None, recv_mode: ReceiverBorrow::None });
            return Some(TypeId::TAPE);
        }
        if ns == kw.ty_pdca && mname == "new" {
            self.check_args_exact(sp, mname, args, &[TypeId::F64]);
            self.out.meta_mut(eid).call = Some(CallKind::Rt { op: RtOp::DemingPdcaNew, extra_const0: None, recv_mode: ReceiverBorrow::None });
            return Some(TypeId::PDCA_TRAINER);
        }
        None
    }

    fn check_simd_call(&mut self, eid: ExprId, sp: Span, mname: &str, args: &[ExprId]) -> TypeId {
        if let Some(ty) = self.check_simd_slice_call(eid, sp, mname, args) { return ty; }
        if let Some(ty) = self.check_simd_gpu_call(eid, sp, mname, args) { return ty; }
        let s_u8 = self.env.get_slice(TypeId::U8, false).unwrap_or(TypeId::ERROR);
        let s_i8 = self.env.get_slice(TypeId::I8, false).unwrap_or(TypeId::ERROR);
        let s_i32_mut = self.env.get_slice(TypeId::I32, true).unwrap_or(TypeId::ERROR);
        let vec_f64_ref = self.env.get_ref(TypeId::VEC_F64, false).unwrap_or(TypeId::VEC_F64);
        let vec_f64_mut = self.env.get_ref(TypeId::VEC_F64, true).unwrap_or(TypeId::VEC_F64);
        let vec_i64_ref = self.env.get_ref(TypeId::VEC_I64, false).unwrap_or(TypeId::VEC_I64);
        let t_ref = self.env.get_ref(TypeId::TENSOR, false).unwrap_or(TypeId::TENSOR);
        let bytes_ref = self.env.get_ref(TypeId::BYTES, false).unwrap_or(TypeId::BYTES);
        let bytes_mut = self.env.get_ref(TypeId::BYTES, true).unwrap_or(TypeId::BYTES);
        let (op, params, ret) = match mname {
            "ternary_matvec_par" => (
                RtOp::SimdTernaryMatVecPar,
                vec![s_u8, s_i8, s_i32_mut, TypeId::I64, TypeId::I64, TypeId::I64],
                TypeId::UNIT,
            ),
            "ternary_gemm_batch" => (
                RtOp::SimdTernaryGemmBatch,
                vec![bytes_ref, vec_f64_ref, TypeId::F64, TypeId::I64, TypeId::I64, TypeId::I64],
                TypeId::VEC_F64,
            ),
            "dot_f64" => (RtOp::SimdDotF64, vec![vec_f64_ref, vec_f64_ref], TypeId::F64),
            "sum_f64" => (RtOp::SimdSumF64, vec![vec_f64_ref], TypeId::F64),
            "axpy_f64" => (RtOp::SimdAxpyF64, vec![TypeId::F64, vec_f64_ref, vec_f64_mut], TypeId::UNIT),
            "push_f32_le_vec" => (RtOp::SimdBytesPushF32Vec, vec![bytes_mut, vec_f64_ref], TypeId::UNIT),
            "read_f32_le_vec" => (RtOp::SimdBytesReadF32Vec, vec![s_u8, TypeId::I64, TypeId::I64], TypeId::VEC_F64),
            "adamw_f64" => (RtOp::SimdAdamwF64, vec![vec_f64_mut, vec_f64_ref, vec_f64_mut, vec_f64_mut, TypeId::F64, TypeId::I64], TypeId::UNIT),
            "retrain_adamw_f64" => (RtOp::SimdRetrainAdamwF64, vec![vec_f64_mut, vec_f64_ref, vec_f64_mut, vec_f64_mut, bytes_ref, vec_f64_ref], TypeId::UNIT),
            "slice_f64" => (RtOp::SimdSliceF64, vec![vec_f64_ref, TypeId::I64, TypeId::I64], TypeId::VEC_F64),
            "fill_retrain_grad" => (RtOp::SimdFillRetrainGrad, vec![vec_f64_ref, vec_f64_ref, vec_f64_ref, bytes_ref, TypeId::I64, vec_f64_mut], TypeId::UNIT),
            "push_rigidity" => (RtOp::SimdPushRigidity, vec![bytes_mut, vec_f64_ref, vec_f64_ref, TypeId::BOOL], TypeId::UNIT),
            "accum_dw_outer" => (RtOp::SimdAccumDwOuter, vec![vec_f64_ref, vec_f64_ref, vec_f64_mut, TypeId::I64, TypeId::I64, TypeId::I64, TypeId::I64], TypeId::UNIT),
            "zeros_f64" => (RtOp::SimdZerosF64, vec![TypeId::I64], TypeId::VEC_F64),
            "zero_f64" => (RtOp::SimdZeroF64, vec![vec_f64_mut], TypeId::UNIT),
            "pack_ternary_dual" => (RtOp::SimdPackTernaryDual, vec![vec_f64_ref, TypeId::I64, TypeId::I64, TypeId::I64, bytes_mut, bytes_mut], TypeId::F64),
            "transpose_f64" => (RtOp::SimdTransposeF64, vec![vec_f64_ref, TypeId::I64, TypeId::I64, vec_f64_mut], TypeId::UNIT),
            "rmsnorm_fwd_f64" => (RtOp::SimdRmsnormFwdF64, vec![vec_f64_ref, vec_f64_ref, TypeId::I64, TypeId::I64, TypeId::I64, vec_f64_mut], TypeId::VEC_F64),
            "rmsnorm_bwd_f64" => (RtOp::SimdRmsnormBwdF64, vec![vec_f64_ref, vec_f64_ref, vec_f64_ref, vec_f64_ref, vec_f64_mut, vec_i64_ref], TypeId::VEC_F64),
            "swiglu_fwd_f64" => (RtOp::SimdSwigluFwdF64, vec![vec_f64_ref, vec_f64_ref], TypeId::VEC_F64),
            "swiglu_bwd_f64" => (RtOp::SimdSwigluBwdF64, vec![vec_f64_ref, vec_f64_ref, vec_f64_ref, vec_f64_mut, vec_f64_mut], TypeId::UNIT),
            "rope_apply_f64" => (RtOp::SimdRopeApplyF64, vec![vec_f64_mut, TypeId::I64, TypeId::I64, TypeId::I64, TypeId::BOOL], TypeId::UNIT),
            "bidir_mha_fwd_f64" => (RtOp::SimdBidirMhaFwdF64, vec![vec_f64_ref, vec_f64_ref, vec_f64_ref, vec_i64_ref, vec_f64_mut], TypeId::VEC_F64),
            "bidir_mha_bwd_f64" => (RtOp::SimdBidirMhaBwdF64, vec![vec_f64_ref, vec_f64_ref, vec_f64_ref, vec_f64_ref, vec_f64_ref, vec_i64_ref, vec_f64_mut, vec_f64_mut], TypeId::VEC_F64),
            "vocab_ptr_loss_dz" => (RtOp::SimdVocabPtrLossDz, vec![t_ref, vec_f64_ref, vec_i64_ref, vec_f64_ref, vec_f64_mut], TypeId::VEC_F64),
            "retrain_adamw_fused" => (RtOp::SimdRetrainAdamwFused, vec![vec_f64_mut, vec_f64_ref, vec_f64_ref, vec_f64_mut, vec_f64_mut, bytes_ref, vec_f64_ref], TypeId::UNIT),
            _ => {
                self.diags.push(Diagnostic::error("E0425", sp, format!("unknown `simd::` function `{mname}`")));
                return TypeId::ERROR;
            }
        };
        self.check_args_exact(sp, mname, args, &params);
        self.out.meta_mut(eid).call = Some(CallKind::Rt { op, extra_const0: None, recv_mode: ReceiverBorrow::None });
        ret
    }

    fn check_simd_gpu_call(&mut self, eid: ExprId, sp: Span, mname: &str, args: &[ExprId]) -> Option<TypeId> {
        let vf_r = self.env.get_ref(TypeId::VEC_F64, false).unwrap_or(TypeId::VEC_F64);
        let vf_m = self.env.get_ref(TypeId::VEC_F64, true).unwrap_or(TypeId::VEC_F64);
        let vi_r = self.env.get_ref(TypeId::VEC_I64, false).unwrap_or(TypeId::VEC_I64);
        let (op, params, ret) = match mname {
            "gpu_available" => (RtOp::SimdGpuAvailable, vec![], TypeId::BOOL),
            "gpu_alloc_f32" => (RtOp::SimdGpuAllocF32, vec![TypeId::I64], TypeId::I64),
            "gpu_free" => (RtOp::SimdGpuFree, vec![TypeId::I64], TypeId::UNIT),
            "gpu_upload_f64" => (RtOp::SimdGpuUploadF64, vec![TypeId::I64, vf_r, TypeId::I64], TypeId::BOOL),
            "gpu_download_f64" => (RtOp::SimdGpuDownloadF64, vec![TypeId::I64, vf_m, TypeId::I64], TypeId::BOOL),
            "gpu_graph_begin" => (RtOp::SimdGpuGraphBegin, vec![], TypeId::BOOL),
            "gpu_graph_commit" => (RtOp::SimdGpuGraphCommit, vec![], TypeId::BOOL),
            "gpu_bitnet_new" => (RtOp::SimdGpuBitnetNew, vec![vi_r, vf_r, vf_r], TypeId::I64),
            "gpu_bitnet_fwd_h" => (RtOp::SimdGpuBitnetFwdH, vec![TypeId::I64, vf_r, TypeId::I64, TypeId::I64, TypeId::I64], TypeId::VEC_F64),
            "gpu_bitnet_bwd_step" => (RtOp::SimdGpuBitnetBwdStep, vec![TypeId::I64, vf_r, TypeId::I64, TypeId::I64, TypeId::I64, vf_r], TypeId::VEC_F64),
            "gpu_bitnet_sync" => (RtOp::SimdGpuBitnetSync, vec![TypeId::I64, vf_m, vf_m], TypeId::BOOL),
            "gpu_bitnet_sync_grads" => (RtOp::SimdGpuBitnetSyncGrads, vec![TypeId::I64, vf_m, vf_m], TypeId::BOOL),
            "gpu_bitnet_upload_w" => (RtOp::SimdGpuBitnetUploadW, vec![TypeId::I64, vf_r, vf_r], TypeId::BOOL),
            "gpu_bitnet_free" => (RtOp::SimdGpuBitnetFree, vec![TypeId::I64], TypeId::UNIT),
            "gpu_bitnet_init_vocab" => (RtOp::SimdGpuBitnetInitVocab, vec![TypeId::I64, vi_r, vf_r, vf_r, vf_r], TypeId::BOOL),
            "gpu_bitnet_sync_vocab" => (RtOp::SimdGpuBitnetSyncVocab, vec![TypeId::I64, vf_m, vf_m], TypeId::BOOL),
            "gpu_bitnet_step_vocab" => (RtOp::SimdGpuBitnetStepVocab, vec![TypeId::I64, vi_r, vi_r, vi_r, vf_r], TypeId::VEC_F64),
            "gpu_bitnet_eval_loss" => (RtOp::SimdGpuBitnetEvalLoss, vec![TypeId::I64, vi_r, vi_r, TypeId::I64, vf_r], TypeId::F64),
            "gpu_bitnet_eval_cand" => (RtOp::SimdGpuBitnetEvalCand, vec![TypeId::I64, vi_r, TypeId::I64, TypeId::I64, vf_r], TypeId::VEC_F64),
            _ => return None,
        };
        self.check_args_exact(sp, mname, args, &params);
        self.out.meta_mut(eid).call = Some(CallKind::Rt { op, extra_const0: None, recv_mode: ReceiverBorrow::None });
        Some(ret)
    }

    fn check_simd_slice_call(&mut self, eid: ExprId, sp: Span, mname: &str, args: &[ExprId]) -> Option<TypeId> {
        let s_u8 = self.env.get_slice(TypeId::U8, false).unwrap_or(TypeId::ERROR);
        let s_i8 = self.env.get_slice(TypeId::I8, false).unwrap_or(TypeId::ERROR);
        let s_i32 = self.env.get_slice(TypeId::I32, false).unwrap_or(TypeId::ERROR);
        let s_i32_mut = self.env.get_slice(TypeId::I32, true).unwrap_or(TypeId::ERROR);
        let s_f32 = self.env.get_slice(TypeId::F32, false).unwrap_or(TypeId::ERROR);
        let s_f32_mut = self.env.get_slice(TypeId::F32, true).unwrap_or(TypeId::ERROR);
        let (op, params, ret) = match mname {
            "dot_i8" => (IrSimdOp::I8Dot, vec![s_i8, s_i8], TypeId::I64),
            "hadd_i32" => (IrSimdOp::I32HAdd, vec![s_i32], TypeId::I32),
            "fma_f32" => (IrSimdOp::F32Fma, vec![TypeId::F32, s_f32, s_f32_mut], TypeId::UNIT),
            "ternary_matvec" => (IrSimdOp::TernaryMatVec, vec![s_u8, s_i8, s_i32_mut, TypeId::I64, TypeId::I64], TypeId::UNIT),
            _ => return None,
        };
        self.check_args_exact(sp, mname, args, &params);
        self.out.meta_mut(eid).call = Some(CallKind::Simd(op));
        Some(ret)
    }

    fn check_deming_module_call(&mut self, eid: ExprId, sp: Span, mname: &str, args: &[ExprId]) -> TypeId {
        if mname == "train" {
            self.diags.push(Diagnostic::error(
                "E0610",
                sp,
                "high-level training loop `deming::train()` scheduled for v1.1",
            ));
            return TypeId::ERROR;
        }
        let t_ref = self.env.get_ref(TypeId::TENSOR, false).unwrap_or(TypeId::TENSOR);
        let t_mut = self.env.get_ref(TypeId::TENSOR, true).unwrap_or(TypeId::TENSOR);
        let vec_f64_ref = self.env.get_ref(TypeId::VEC_F64, false).unwrap_or(TypeId::VEC_F64);
        let ret_res = self.env.containers.res_tys.get(&(TypeId::TENSOR, TypeId::STR)).copied().unwrap_or(TypeId::ERROR);
        let (op, params, ret) = match mname {
            "zeros" => (RtOp::DemingZeros, vec![TypeId::I64, TypeId::I64], TypeId::TENSOR),
            "ones" => (RtOp::DemingOnes, vec![TypeId::I64, TypeId::I64], TypeId::TENSOR),
            "from_vec" => (RtOp::DemingFromVec, vec![vec_f64_ref, TypeId::I64, TypeId::I64], TypeId::TENSOR),
            "randn" => (RtOp::DemingRandn, vec![TypeId::I64, TypeId::I64, TypeId::I64], TypeId::TENSOR),
            "tape_new" => (RtOp::DemingTapeNew, vec![], TypeId::TAPE),
            "pdca_new" => (RtOp::DemingPdcaNew, vec![TypeId::F64], TypeId::PDCA_TRAINER),
            "adamw_step" => (RtOp::DemingAdamwStep, vec![t_mut, t_ref, t_mut, t_mut, TypeId::F64, TypeId::I64], TypeId::UNIT),
            "save_dmg" => (RtOp::DemingSaveDmg, vec![TypeId::STR, t_ref], TypeId::BOOL),
            "load_dmg" => (RtOp::DemingLoadDmg, vec![TypeId::STR], ret_res),
            _ => match self.match_deming_wave_c(mname) {
                Some(hit) => hit,
                None => {
                    self.diags.push(Diagnostic::error("E0425", sp, format!("unknown `deming::` function `{mname}`")));
                    return TypeId::ERROR;
                }
            },
        };
        self.check_args_exact(sp, mname, args, &params);
        self.out.meta_mut(eid).call = Some(CallKind::Rt { op, extra_const0: None, recv_mode: ReceiverBorrow::None });
        ret
    }
}
