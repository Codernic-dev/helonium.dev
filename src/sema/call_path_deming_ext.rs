// SPDX-License-Identifier: Apache-2.0

use crate::rt::RtOp;

use super::checker_core::FnChecker;
use super::types::TypeId;

impl<'a> FnChecker<'a> {
    pub(super) fn match_deming_wave_c(
        &self,
        mname: &str,
    ) -> Option<(RtOp, Vec<TypeId>, TypeId)> {
        let t_ref = self.env.get_ref(TypeId::TENSOR, false).unwrap_or(TypeId::TENSOR);
        let b_ref = self.env.get_ref(TypeId::BYTES, false).unwrap_or(TypeId::BYTES);
        let vf_r = self.env.get_ref(TypeId::VEC_F64, false).unwrap_or(TypeId::VEC_F64);
        let vf_m = self.env.get_ref(TypeId::VEC_F64, true).unwrap_or(TypeId::VEC_F64);
        let res = match mname {
            "quant_q4_pack" => (RtOp::DemingQuantQ4Pack, vec![t_ref], TypeId::BYTES),
            "quant_q4_dot" => (RtOp::DemingQuantQ4Dot, vec![b_ref, vf_r], TypeId::F64),
            "quant_q6_pack" => (RtOp::DemingQuantQ6Pack, vec![t_ref], TypeId::BYTES),
            "quant_q6_dequant" => (RtOp::DemingQuantQ6Dequant, vec![b_ref, TypeId::I64, TypeId::I64], TypeId::TENSOR),
            "kv_prefix_new" => (RtOp::KvPrefixNew, vec![TypeId::I64], TypeId::I64),
            "kv_prefix_put" => (RtOp::KvPrefixPut, vec![TypeId::I64, TypeId::STR, b_ref], TypeId::STR),
            "kv_prefix_get" => (RtOp::KvPrefixGet, vec![TypeId::I64, TypeId::STR], TypeId::BYTES),
            "kv_prefix_stats" => (RtOp::KvPrefixStats, vec![TypeId::I64], TypeId::JSON),
            "grpo_advantages" => (RtOp::DemingGrpoAdvantages, vec![vf_r], TypeId::VEC_F64),
            "pppo_prefix_weights" => (RtOp::DemingPppoPrefixWeights, vec![vf_r, vf_r, TypeId::F64, TypeId::F64], TypeId::VEC_F64),
            "grpo_step" => (RtOp::DemingGrpoStep, vec![vf_m, vf_r, vf_r, TypeId::F64], TypeId::F64),
            _ => return None,
        };
        Some(res)
    }
}
