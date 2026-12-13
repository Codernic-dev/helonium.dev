// SPDX-License-Identifier: Apache-2.0

use crate::ast::ExprId;
use crate::rt::RtOp;
use crate::span::{Diagnostic, Span};

use super::checker_core::FnChecker;
use super::scope_types::{CallKind, FieldAccessInfo};
use super::types::TypeId;

impl<'a> FnChecker<'a> {
    pub(super) fn check_json_method(
        &mut self,
        eid: ExprId,
        mname: &str,
        deref_count: u8,
        behind_immut: bool,
        recv_sp: Span,
        method_span: Span,
        args: &[ExprId],
    ) -> Option<TypeId> {
        self.out.uses_rt = true;
        let (need, op, params, ret): (u8, RtOp, &[TypeId], TypeId) = match mname {
            "is_valid" => (1, RtOp::JsonIsValid, &[], TypeId::BOOL),
            "get_str" => (1, RtOp::JsonGetStr, &[TypeId::STR], TypeId::STR),
            "get_i64" => (1, RtOp::JsonGetI64, &[TypeId::STR], TypeId::I64),
            "get_f64" => (1, RtOp::JsonGetF64, &[TypeId::STR], TypeId::F64),
            "get_bool" => (1, RtOp::JsonGetBool, &[TypeId::STR], TypeId::BOOL),
            "set_str" => (2, RtOp::JsonSetStr, &[TypeId::STR, TypeId::STR], TypeId::UNIT),
            "set_i64" => (2, RtOp::JsonSetI64, &[TypeId::STR, TypeId::I64], TypeId::UNIT),
            "set_f64" => (2, RtOp::JsonSetF64, &[TypeId::STR, TypeId::F64], TypeId::UNIT),
            "set_bool" => (2, RtOp::JsonSetBool, &[TypeId::STR, TypeId::BOOL], TypeId::UNIT),
            "set_json" => (2, RtOp::JsonSetJson, &[TypeId::STR, TypeId::JSON], TypeId::UNIT),
            "push_str" => (2, RtOp::JsonPushStr, &[TypeId::STR], TypeId::UNIT),
            "push_i64" => (2, RtOp::JsonPushI64, &[TypeId::I64], TypeId::UNIT),
            "push_f64" => (2, RtOp::JsonPushF64, &[TypeId::F64], TypeId::UNIT),
            "push_json" => (2, RtOp::JsonPushJson, &[TypeId::JSON], TypeId::UNIT),
            "len" => (1, RtOp::JsonLen, &[], TypeId::I64),
            "at" => (1, RtOp::JsonAt, &[TypeId::I64], TypeId::JSON),
            "stringify" => (1, RtOp::JsonStringify, &[], TypeId::STR),
            _ => return None,
        };
        self.check_args_exact(method_span, mname, args, params);
        let rm = self.make_recv_mode(need, deref_count, behind_immut, mname, recv_sp);
        self.out.meta_mut(eid).call = Some(CallKind::Rt { op, extra_const0: None, recv_mode: rm });
        Some(ret)
    }

    pub(super) fn check_server_method(
        &mut self, eid: ExprId, mname: &str, deref_count: u8, behind_immut: bool,
        recv_sp: Span, method_span: Span, args: &[ExprId],
    ) -> Option<TypeId> {
        self.out.uses_rt = true;
        if matches!(mname, "serve_workers" | "accept_pooled" | "serve") {
            return Some(self.check_server_serve(eid, mname, method_span, args));
        }
        let opt_req = self.env.containers.opt_tys.get(&TypeId::REQUEST).copied().unwrap_or(TypeId::ERROR);
        let (need, op, params, ret): (u8, RtOp, &[TypeId], TypeId) = match mname {
            "accept" => (1, RtOp::HttpServerAccept, &[], TypeId::REQUEST),
            "try_accept" => (1, RtOp::HttpServerTryAccept, &[], opt_req),
            "accept_timeout_ms" => (1, RtOp::HttpServerAcceptTimeout, &[TypeId::I64], opt_req),
            "local_addr" => (1, RtOp::HttpServerLocalAddr, &[], TypeId::STR),
            "is_closed" => (1, RtOp::HttpServerIsClosed, &[], TypeId::BOOL),
            "clone" => (1, RtOp::HttpServerClone, &[], TypeId::SERVER),
            "shutdown" => (1, RtOp::HttpServerShutdown, &[], TypeId::UNIT),
            "close" => (1, RtOp::HttpServerClose, &[], TypeId::UNIT),
            _ => return None,
        };
        self.check_args_exact(method_span, mname, args, params);
        let rm = self.make_recv_mode(need, deref_count, behind_immut, mname, recv_sp);
        self.out.meta_mut(eid).call = Some(CallKind::Rt { op, extra_const0: None, recv_mode: rm });
        Some(ret)
    }

    fn check_server_serve(&mut self, eid: ExprId, mname: &str, sp: Span, args: &[ExprId]) -> TypeId {
        let cb_idx = if mname == "serve_workers" || mname == "accept_pooled" {
            if args.len() != 2 {
                self.diags.push(Diagnostic::error("E0061", sp, "`serve_workers` / `accept_pooled` expects (workers: i64, handler)"));
                return TypeId::ERROR;
            }
            let wt = self.check_expr(args[0], Some(TypeId::I64));
            if !self.unify(TypeId::I64, wt) { self.type_mismatch(self.ast.expr_span(args[0]), TypeId::I64, wt); }
            1
        } else {
            if args.len() != 1 {
                self.diags.push(Diagnostic::error("E0061", sp, "`serve` expects (handler)"));
                return TypeId::ERROR;
            }
            0
        };
        let rty = self.check_callback_arg(args[cb_idx], &[TypeId::REQUEST], true, sp);
        if !self.unify(TypeId::UNIT, rty) { self.type_mismatch(sp, TypeId::UNIT, rty); }
        self.out.meta_mut(eid).call = Some(CallKind::SyncClosure { op: RtOp::HttpServerServeWorkers });
        TypeId::UNIT
    }

    pub(super) fn check_request_method(
        &mut self,
        eid: ExprId,
        mname: &str,
        deref_count: u8,
        behind_immut: bool,
        recv_sp: Span,
        method_span: Span,
        args: &[ExprId],
    ) -> Option<TypeId> {
        self.out.uses_rt = true;
        if mname == "respond_json" || mname == "respond_text" {
            let is_json = mname == "respond_json";
            self.check_args_exact(method_span, mname, args, &[TypeId::I64, TypeId::STR]);
            let rm = self.make_recv_mode(0, deref_count, behind_immut, mname, recv_sp);
            self.out.meta_mut(eid).call = Some(CallKind::HttpRespond { is_json, recv_mode: rm });
            return Some(TypeId::UNIT);
        }
        if let Some(ret) = self.check_request_stream_method(eid, mname, deref_count, behind_immut, recv_sp, method_span, args) {
            return Some(ret);
        }
        let (need, op, params, ret): (u8, RtOp, &[TypeId], TypeId) = match mname {
            "method" => (1, RtOp::HttpReqMethod, &[], TypeId::STR),
            "path" => (1, RtOp::HttpReqPath, &[], TypeId::STR),
            "body" => (1, RtOp::HttpReqBody, &[], TypeId::STR),
            "body_bytes" => (1, RtOp::HttpReqBodyBytes, &[], TypeId::BYTES),
            "headers_json" => (1, RtOp::HttpReqHeadersJson, &[], TypeId::JSON),
            "query_json" => (1, RtOp::HttpReqQueryJson, &[], TypeId::JSON),
            "remote_addr" => (1, RtOp::HttpReqRemoteAddr, &[], TypeId::STR),
            "query" => (1, RtOp::HttpReqQuery, &[TypeId::STR], TypeId::STR),
            "header" => (1, RtOp::HttpReqHeader, &[TypeId::STR], TypeId::STR),
            "set_header" => (2, RtOp::HttpReqSetHeader, &[TypeId::STR, TypeId::STR], TypeId::UNIT),
            _ => return None,
        };
        self.check_args_exact(method_span, mname, args, params);
        let rm = self.make_recv_mode(need, deref_count, behind_immut, mname, recv_sp);
        self.out.meta_mut(eid).call = Some(CallKind::Rt { op, extra_const0: None, recv_mode: rm });
        Some(ret)
    }

    pub(super) fn check_resp_method(
        &mut self,
        eid: ExprId,
        mname: &str,
        recv: super::method_builtins_net_ext::NetRecv,
        method_span: Span,
        args: &[ExprId],
    ) -> Option<TypeId> {
        let deref_count = recv.deref_count;
        match mname {
            "status" => {
                self.check_args_exact(method_span, "status", args, &[]);
                self.out.meta_mut(eid).field = Some(FieldAccessInfo { slot_offset: 0, deref_count });
                Some(TypeId::I64)
            }
            "body" => {
                self.check_args_exact(method_span, "body", args, &[]);
                self.out.meta_mut(eid).field = Some(FieldAccessInfo { slot_offset: 1, deref_count });
                Some(TypeId::STR)
            }
            "header" => {
                self.out.uses_rt = true;
                self.check_args_exact(method_span, "header", args, &[TypeId::STR]);
                let rm = self.make_recv_mode(1, deref_count, recv.behind_immut, mname, recv.recv_sp);
                self.out.meta_mut(eid).call = Some(CallKind::Rt { op: RtOp::HttpRespHeader, extra_const0: None, recv_mode: rm });
                Some(TypeId::STR)
            }
            "headers_json" => {
                self.out.uses_rt = true;
                self.check_args_exact(method_span, "headers_json", args, &[]);
                let rm = self.make_recv_mode(1, deref_count, recv.behind_immut, mname, recv.recv_sp);
                self.out.meta_mut(eid).call = Some(CallKind::Rt { op: RtOp::HttpRespHeadersJson, extra_const0: None, recv_mode: rm });
                Some(TypeId::JSON)
            }
            "body_bytes" => {
                self.out.uses_rt = true;
                self.check_args_exact(method_span, "body_bytes", args, &[]);
                let rm = self.make_recv_mode(1, deref_count, recv.behind_immut, mname, recv.recv_sp);
                self.out.meta_mut(eid).call = Some(CallKind::Rt { op: RtOp::HttpRespBodyBytes, extra_const0: None, recv_mode: rm });
                Some(TypeId::BYTES)
            }
            _ => None,
        }
    }
}
