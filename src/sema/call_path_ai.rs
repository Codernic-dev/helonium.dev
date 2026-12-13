// SPDX-License-Identifier: Apache-2.0

use crate::ast::ExprId;
use crate::intern::Sym;
use crate::rt::RtOp;
use crate::span::{Diagnostic, Span};

use super::checker_core::FnChecker;
use super::scope_types::{CallKind, ReceiverBorrow};
use super::types::TypeId;

impl<'a> FnChecker<'a> {
    pub(super) fn check_ai_path_calls(
        &mut self,
        eid: ExprId,
        ns: Sym,
        member_span: Span,
        mname: &str,
        args: &[ExprId],
    ) -> Option<TypeId> {
        let kw = &self.interner.kw;
        if ns == kw.ty_ai_model {
            return Some(self.check_ai_model_ctor(eid, member_span, mname, args));
        }
        if ns == kw.mod_ai {
            return Some(self.check_ai_func(eid, member_span, mname, args));
        }
        None
    }

    fn check_ai_model_ctor(&mut self, eid: ExprId, member_span: Span, mname: &str, args: &[ExprId]) -> TypeId {
        let (op, params, ret): (RtOp, &[TypeId], TypeId) = match mname {
            "openai" => (RtOp::AiModelOpenAi, &[TypeId::STR, TypeId::STR], TypeId::AI_MODEL),
            "openai_secret" => (RtOp::AiOpenAiSecret, &[TypeId::STR, TypeId::SECRET_STR], TypeId::AI_MODEL),
            "gemini" => (RtOp::AiModelGemini, &[TypeId::STR, TypeId::STR], TypeId::AI_MODEL),
            "gemini_secret" => (RtOp::AiGeminiSecret, &[TypeId::STR, TypeId::SECRET_STR], TypeId::AI_MODEL),
            "endpoint" => (RtOp::AiModelEndpoint, &[TypeId::STR, TypeId::STR, TypeId::STR], TypeId::AI_MODEL),
            "endpoint_secret" => (RtOp::AiEndpointSecret, &[TypeId::STR, TypeId::STR, TypeId::SECRET_STR], TypeId::AI_MODEL),
            _ => {
                self.diags.push(Diagnostic::error("E0425", member_span, format!("unknown `AiModel::` constructor `{}`", mname)));
                return TypeId::ERROR;
            }
        };
        self.check_args_exact(member_span, mname, args, params);
        self.out.meta_mut(eid).call = Some(CallKind::Rt { op, extra_const0: None, recv_mode: ReceiverBorrow::None });
        ret
    }

    fn check_ai_func(&mut self, eid: ExprId, member_span: Span, mname: &str, args: &[ExprId]) -> TypeId {
        let ref_vec_i64 = self.env.get_ref(TypeId::VEC_I64, false).unwrap_or(TypeId::ERROR);
        let (op, params, ret): (RtOp, Vec<TypeId>, TypeId) = match mname {
            "prompt_safe" => (RtOp::AiPromptSafe, vec![TypeId::STR], TypeId::BOOL),
            "sanitize_prompt" => (RtOp::AiSanitizePrompt, vec![TypeId::STR], TypeId::STR),
            "estimate_tokens" => (RtOp::AiEstimateTokens, vec![TypeId::STR], TypeId::I64),
            "embed_hash" => (RtOp::AiEmbedHash, vec![TypeId::STR, TypeId::I64], TypeId::VEC_I64),
            "cosine_sim" => (RtOp::AiCosineSim, vec![ref_vec_i64, ref_vec_i64], TypeId::I64),
            "rlvr_score" => (RtOp::AiRlvrScore, vec![TypeId::STR], TypeId::JSON),
            "tar_start_record" => (RtOp::AiTarStartRecord, vec![TypeId::STR], TypeId::BOOL),
            "tar_start_replay" => (RtOp::AiTarStartReplay, vec![TypeId::STR], TypeId::BOOL),
            "tar_record" => (RtOp::AiTarRecord, vec![TypeId::STR, TypeId::STR, TypeId::STR], TypeId::STR),
            "tar_replay" => (RtOp::AiTarReplay, vec![TypeId::STR, TypeId::STR], TypeId::STR),
            "tar_hash" => (RtOp::AiTarHash, vec![], TypeId::STR),
            "budget_enter" => (RtOp::AiBudgetEnter, vec![TypeId::I64, TypeId::I64, TypeId::I64], TypeId::BOOL),
            "budget_consume" => (RtOp::AiBudgetConsume, vec![TypeId::I64, TypeId::I64], TypeId::BOOL),
            "budget_remaining" => (RtOp::AiBudgetRemaining, vec![], TypeId::JSON),
            _ => {
                self.diags.push(Diagnostic::error("E0425", member_span, format!("unknown `ai::` function `{}`", mname)));
                return TypeId::ERROR;
            }
        };
        self.check_args_exact(member_span, mname, args, &params);
        self.out.meta_mut(eid).call = Some(CallKind::Rt { op, extra_const0: None, recv_mode: ReceiverBorrow::None });
        ret
    }
}
