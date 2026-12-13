// SPDX-License-Identifier: Apache-2.0

use crate::ast::ExprId;
use crate::rt::RtOp;
use crate::span::Span;

use super::checker_core::FnChecker;
use super::scope_types::CallKind;
use super::types::{Ty, TypeId};

pub(super) struct NetRecv {
    pub deref_count: u8,
    pub behind_immut: bool,
    pub recv_sp: Span,
}

impl<'a> FnChecker<'a> {
    pub(super) fn check_http_type_method(
        &mut self, eid: ExprId, base_ty: TypeId, mname: &str, recv: NetRecv, method_span: Span, args: &[ExprId],
    ) -> Option<TypeId> {
        let (dc, bi, rsp) = (recv.deref_count, recv.behind_immut, recv.recv_sp);
        match *self.env.ty(base_ty) {
            Ty::Server => self.check_server_method(eid, mname, dc, bi, rsp, method_span, args),
            Ty::Request => self.check_request_method(eid, mname, dc, bi, rsp, method_span, args),
            Ty::HttpResp => self.check_resp_method(eid, mname, recv, method_span, args),
            Ty::SseSink => self.check_sse_method(eid, mname, recv, method_span, args),
            _ => None,
        }
    }

    pub(super) fn check_request_stream_method(
        &mut self, eid: ExprId, mname: &str, deref_count: u8, behind_immut: bool,
        recv_sp: Span, method_span: Span, args: &[ExprId],
    ) -> Option<TypeId> {
        if mname == "respond_with" || mname == "respond_bytes" {
            let (op, bty) = if mname == "respond_bytes" { (RtOp::HttpReqRespondBytes, TypeId::BYTES) } else { (RtOp::HttpReqRespond, TypeId::STR) };
            self.check_args_exact(method_span, mname, args, &[TypeId::I64, TypeId::STR, bty]);
            let rm = self.make_recv_mode(0, deref_count, behind_immut, mname, recv_sp);
            self.out.meta_mut(eid).call = Some(CallKind::Rt { op, extra_const0: None, recv_mode: rm });
            return Some(TypeId::UNIT);
        }
        if mname == "respond_with_headers" || mname == "respond_bytes_with_headers" {
            let (op, bty) = if mname == "respond_bytes_with_headers" {
                (RtOp::HttpReqRespondBytesHeaders, TypeId::BYTES)
            } else {
                (RtOp::HttpReqRespondHeaders, TypeId::STR)
            };
            self.check_args_exact(method_span, mname, args, &[TypeId::I64, TypeId::STR, TypeId::STR, bty]);
            let rm = self.make_recv_mode(0, deref_count, behind_immut, mname, recv_sp);
            self.out.meta_mut(eid).call = Some(CallKind::Rt { op, extra_const0: None, recv_mode: rm });
            return Some(TypeId::UNIT);
        }
        if mname == "start_sse" || mname == "upgrade_ws" {
            let (op, ret) = if mname == "start_sse" { (RtOp::HttpReqStartSse, TypeId::SSE_SINK) } else { (RtOp::HttpReqUpgradeWs, TypeId::I64) };
            self.check_args_exact(method_span, mname, args, &[]);
            let rm = self.make_recv_mode(0, deref_count, behind_immut, mname, recv_sp);
            self.out.meta_mut(eid).call = Some(CallKind::Rt { op, extra_const0: None, recv_mode: rm });
            return Some(ret);
        }
        None
    }

    pub(super) fn check_sse_method(
        &mut self, eid: ExprId, mname: &str, recv: NetRecv, method_span: Span, args: &[ExprId],
    ) -> Option<TypeId> {
        self.out.uses_rt = true;
        let (op, params, ret): (RtOp, &[TypeId], TypeId) = match mname {
            "send" => (RtOp::HttpSseSend, &[TypeId::STR, TypeId::STR], TypeId::BOOL),
            "close" => (RtOp::HttpSseClose, &[], TypeId::BOOL),
            "is_open" => (RtOp::HttpSseIsOpen, &[], TypeId::BOOL),
            "pipe_post" => (RtOp::HttpSsePipePost, &[TypeId::STR, TypeId::STR, TypeId::STR, TypeId::I64], TypeId::STR),
            _ => return None,
        };
        self.check_args_exact(method_span, mname, args, params);
        let rm = self.make_recv_mode(1, recv.deref_count, recv.behind_immut, mname, recv.recv_sp);
        self.out.meta_mut(eid).call = Some(CallKind::Rt { op, extra_const0: None, recv_mode: rm });
        Some(ret)
    }
}
