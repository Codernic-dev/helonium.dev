// SPDX-License-Identifier: Apache-2.0

use crate::ast::ExprId;
use crate::intern::Sym;
use crate::rt::RtOp;
use crate::span::{Diagnostic, Span};

use super::checker_core::FnChecker;
use super::scope_types::{CallKind, ReceiverBorrow};
use super::types::TypeId;

impl<'a> FnChecker<'a> {
    pub(super) fn check_net_ws_path_calls(
        &mut self,
        eid: ExprId,
        sp: Span,
        ns: Sym,
        mspan: Span,
        mname: &str,
        args: &[ExprId],
    ) -> Option<TypeId> {
        let kw = &self.interner.kw;
        if ns == kw.mod_http {
            return Some(self.check_http_call_extended(eid, mspan, mname, args));
        }
        if ns == kw.mod_ws {
            return Some(self.check_ws_call(eid, sp, mspan, mname, args));
        }
        None
    }

    fn check_http_call_extended(&mut self, eid: ExprId, mspan: Span, mname: &str, args: &[ExprId]) -> TypeId {
        let (op, params, ret): (RtOp, &[TypeId], TypeId) = match mname {
            "get" => (RtOp::HttpGet, &[TypeId::STR], TypeId::HTTP_RESP),
            "post_json" => (RtOp::HttpPostJson, &[TypeId::STR, TypeId::STR], TypeId::HTTP_RESP),
            "request" => (
                RtOp::HttpRequestFull,
                &[TypeId::STR, TypeId::STR, TypeId::STR, TypeId::STR, TypeId::I64],
                TypeId::HTTP_RESP,
            ),
            "router_new" => (RtOp::RouterNew, &[], TypeId::I64),
            "router_add" => (
                RtOp::RouterAdd,
                &[TypeId::I64, TypeId::STR, TypeId::STR, TypeId::I64],
                TypeId::BOOL,
            ),
            "router_match" => (
                RtOp::RouterMatch,
                &[TypeId::I64, TypeId::STR, TypeId::STR],
                TypeId::I64,
            ),
            "router_param" => (RtOp::RouterParam, &[TypeId::I64, TypeId::STR], TypeId::STR),
            "pool_stats" => (RtOp::HttpClientPoolStats, &[], TypeId::I64),
            _ => {
                self.diags.push(Diagnostic::error("E0425", mspan, format!("unknown `http::` function `{mname}`")));
                return TypeId::ERROR;
            }
        };
        self.check_args_exact(mspan, mname, args, params);
        self.out.meta_mut(eid).call = Some(CallKind::Rt { op, extra_const0: None, recv_mode: ReceiverBorrow::None });
        ret
    }

    fn check_ws_frame_decode(&mut self, eid: ExprId, mspan: Span, args: &[ExprId]) -> TypeId {
        if args.len() != 1 {
            self.diags.push(Diagnostic::error("E0061", mspan, format!("`ws::frame_decode_text` takes 1 argument, found {}", args.len())));
            return TypeId::ERROR;
        }
        let ref_bytes = self.env.get_ref(TypeId::BYTES, false).unwrap_or(TypeId::BYTES);
        let got = self.check_expr(args[0], Some(ref_bytes));
        if got != ref_bytes && got != TypeId::BYTES && got != TypeId::ERROR {
            self.type_mismatch(self.ast.expr_span(args[0]), ref_bytes, got);
        }
        self.out.meta_mut(eid).call = Some(CallKind::Rt { op: RtOp::WsFrameDecode, extra_const0: None, recv_mode: ReceiverBorrow::None });
        TypeId::STR
    }

    fn check_ws_call(&mut self, eid: ExprId, _sp: Span, mspan: Span, mname: &str, args: &[ExprId]) -> TypeId {
        if mname == "frame_decode_text" {
            return self.check_ws_frame_decode(eid, mspan, args);
        }
        let (op, params, ret): (RtOp, &[TypeId], TypeId) = match mname {
            "accept_key" => (RtOp::WsAcceptKey, &[TypeId::STR], TypeId::STR),
            "frame_encode_text" => (RtOp::WsFrameEncode, &[TypeId::STR, TypeId::BOOL], TypeId::BYTES),
            "connect" => (RtOp::WsChannelOpen, &[TypeId::STR], TypeId::I64),
            "send" => (RtOp::WsSend, &[TypeId::I64, TypeId::STR], TypeId::BOOL),
            "recv" => (RtOp::WsRecv, &[TypeId::I64], TypeId::STR),
            "close" => (RtOp::WsClose, &[TypeId::I64], TypeId::BOOL),
            _ => {
                self.diags.push(Diagnostic::error("E0425", mspan, format!("unknown `ws::` function `{mname}`")));
                return TypeId::ERROR;
            }
        };
        self.check_args_exact(mspan, mname, args, params);
        self.out.meta_mut(eid).call = Some(CallKind::Rt { op, extra_const0: None, recv_mode: ReceiverBorrow::None });
        ret
    }
}
