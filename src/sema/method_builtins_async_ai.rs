// SPDX-License-Identifier: Apache-2.0

use crate::ast::ExprId;
use crate::rt::RtOp;
use crate::span::{Diagnostic, Span};

use super::checker_core::FnChecker;
use super::scope_types::{CallKind, ReceiverBorrow};
use super::types::TypeId;

impl<'a> FnChecker<'a> {
    pub(super) fn check_task_method(
        &mut self, eid: ExprId, ret_ty: TypeId, mname: &str, deref_count: u8,
        behind_immut: bool, recv_sp: Span, method_span: Span, args: &[ExprId],
    ) -> Option<TypeId> {
        self.out.uses_rt = true;
        match mname {
            "is_done" => {
                self.check_args_exact(method_span, mname, args, &[]);
                let rm = self.make_recv_mode(1, deref_count, behind_immut, mname, recv_sp);
                self.out.meta_mut(eid).call = Some(CallKind::Rt { op: RtOp::AsyncTaskIsDone, extra_const0: None, recv_mode: rm });
                Some(TypeId::BOOL)
            }
            "await_timeout_ms" => {
                self.check_args_exact(method_span, mname, args, &[TypeId::I64]);
                let rm = self.make_recv_mode(1, deref_count, behind_immut, mname, recv_sp);
                let Some(&opt_ty) = self.env.containers.opt_tys.get(&ret_ty) else {
                    self.diags.push(Diagnostic::error("E0277", method_span, "`await_timeout_ms` requires a non-unit `Task<T>` return type"));
                    return Some(TypeId::ERROR);
                };
                self.out.meta_mut(eid).call = Some(CallKind::Rt { op: RtOp::AsyncAwaitTimeoutMs, extra_const0: None, recv_mode: rm });
                Some(opt_ty)
            }
            "await" | "join" => {
                self.check_args_exact(method_span, mname, args, &[]);
                let rm = self.make_recv_mode(0, deref_count, behind_immut, mname, recv_sp);
                let op = if ret_ty == TypeId::STR { RtOp::AsyncAwaitStr }
                    else if matches!(ret_ty, TypeId::I64 | TypeId::F64 | TypeId::BOOL | TypeId::UNIT) { RtOp::AsyncAwaitScalar }
                    else { RtOp::AsyncMultiAwait };
                self.out.meta_mut(eid).call = Some(CallKind::Rt { op, extra_const0: None, recv_mode: rm });
                Some(ret_ty)
            }
            _ => None,
        }
    }

    pub(super) fn check_channel_method(
        &mut self,
        eid: ExprId,
        elem_ty: TypeId,
        mname: &str,
        deref_count: u8,
        method_span: Span,
        args: &[ExprId],
    ) -> Option<TypeId> {
        self.out.uses_rt = true;
        let is_str = elem_ty == TypeId::STR;
        let is_prim = matches!(elem_ty, TypeId::I64 | TypeId::F64 | TypeId::BOOL | TypeId::STR);
        match mname {
            "send" => {
                self.check_args_exact(method_span, "send", args, &[elem_ty]);
                let op = if is_str { RtOp::ChanSendStr } else if is_prim { RtOp::ChanSendScalar } else { RtOp::ChanMultiSend };
                self.out.meta_mut(eid).call = Some(CallKind::Rt { op, extra_const0: None, recv_mode: ReceiverBorrow::Shared { deref_count } });
                Some(TypeId::UNIT)
            }
            "recv" => {
                self.check_args_exact(method_span, "recv", args, &[]);
                let op = if is_str { RtOp::ChanRecvStr } else if is_prim { RtOp::ChanRecvScalar } else { RtOp::ChanMultiRecv };
                self.out.meta_mut(eid).call = Some(CallKind::Rt { op, extra_const0: None, recv_mode: ReceiverBorrow::Shared { deref_count } });
                Some(elem_ty)
            }
            _ => self.check_channel_ext_method(eid, elem_ty, mname, deref_count, method_span, args),
        }
    }

    fn check_channel_ext_method(
        &mut self, eid: ExprId, elem_ty: TypeId, mname: &str, deref_count: u8, method_span: Span, args: &[ExprId],
    ) -> Option<TypeId> {
        let is_str = elem_ty == TypeId::STR;
        let is_prim = matches!(elem_ty, TypeId::I64 | TypeId::F64 | TypeId::BOOL | TypeId::STR);
        let rb = ReceiverBorrow::Shared { deref_count };
        match mname {
            "try_send" => {
                self.check_args_exact(method_span, mname, args, &[elem_ty]);
                let op = if is_str { RtOp::ChanTrySendStr } else if is_prim { RtOp::ChanTrySendScalar } else { RtOp::ChanTrySendMulti };
                self.out.meta_mut(eid).call = Some(CallKind::Rt { op, extra_const0: None, recv_mode: rb });
                Some(TypeId::BOOL)
            }
            "try_recv" | "recv_opt" => {
                self.check_args_exact(method_span, mname, args, &[]);
                let op = if mname == "try_recv" { RtOp::ChanTryRecv } else { RtOp::ChanRecvOpt };
                self.out.meta_mut(eid).call = Some(CallKind::Rt { op, extra_const0: None, recv_mode: rb });
                Some(self.env.containers.opt_tys.get(&elem_ty).copied().unwrap_or(TypeId::ERROR))
            }
            "recv_timeout_ms" => {
                self.check_args_exact(method_span, mname, args, &[TypeId::I64]);
                self.out.meta_mut(eid).call = Some(CallKind::Rt { op: RtOp::ChanRecvTimeout, extra_const0: None, recv_mode: rb });
                Some(self.env.containers.opt_tys.get(&elem_ty).copied().unwrap_or(TypeId::ERROR))
            }
            "close" | "is_closed" | "len" | "is_empty" => {
                self.check_args_exact(method_span, mname, args, &[]);
                let (op, ret) = match mname {
                    "close" => (RtOp::ChanClose, TypeId::UNIT),
                    "is_closed" => (RtOp::ChanIsClosed, TypeId::BOOL),
                    "is_empty" => (RtOp::ChanIsEmpty, TypeId::BOOL),
                    _ => (RtOp::ChanLen, TypeId::I64),
                };
                self.out.meta_mut(eid).call = Some(CallKind::Rt { op, extra_const0: None, recv_mode: rb });
                Some(ret)
            }
            _ => None,
        }
    }

    pub(super) fn check_ai_method(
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
        if mname == "enable_ockham" {
            if !self.enabled_features.contains("ockham") {
                self.diags.push(Diagnostic::error("E0610", method_span, "feature-plugin `ockham` is not enabled in manifest `features`"));
                return Some(TypeId::ERROR);
            }
            self.check_args_exact(method_span, mname, args, &[TypeId::BOOL]);
            let rm = self.make_recv_mode(1, deref_count, behind_immut, mname, recv_sp);
            self.out.meta_mut(eid).call = Some(CallKind::Rt { op: RtOp::AiEnableOckham, extra_const0: None, recv_mode: rm });
            return Some(TypeId::UNIT);
        }
        let (op, params, ret): (RtOp, &[TypeId], TypeId) = match mname {
            "ask" => (RtOp::AiAsk, &[TypeId::STR], TypeId::STR),
            "ask_with_system" => (RtOp::AiAskSystem, &[TypeId::STR, TypeId::STR], TypeId::STR),
            "ask_json" => (RtOp::AiAskJson, &[TypeId::STR, TypeId::STR], TypeId::JSON),
            _ => return None,
        };
        self.check_args_exact(method_span, mname, args, params);
        let rm = self.make_recv_mode(1, deref_count, behind_immut, mname, recv_sp);
        self.out.meta_mut(eid).call = Some(CallKind::Rt { op, extra_const0: None, recv_mode: rm });
        Some(ret)
    }

    pub(super) fn check_secret_method(
        &mut self,
        eid: ExprId,
        mname: &str,
        deref_count: u8,
        behind_immut: bool,
        recv_sp: Span,
        method_span: Span,
        args: &[ExprId],
    ) -> Option<TypeId> {
        if mname == "expose_for_auth" {
            self.out.uses_rt = true;
            self.check_args_exact(method_span, mname, args, &[]);
            let rm = self.make_recv_mode(1, deref_count, behind_immut, mname, recv_sp);
            self.out.meta_mut(eid).call = Some(CallKind::Rt { op: RtOp::SecretExposeAuth, extra_const0: None, recv_mode: rm });
            Some(TypeId::STR)
        } else {
            None
        }
    }

    pub(super) fn check_plugin_method(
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
        let ref_bytes = self.env.get_ref(TypeId::BYTES, false).unwrap_or(TypeId::BYTES);
        let (need, op, params, ret): (u8, RtOp, Vec<TypeId>, TypeId) = match mname {
            "reload" => (2, RtOp::PluginReload, vec![TypeId::STR], TypeId::BOOL),
            "call1" => (1, RtOp::PluginCallI64, vec![TypeId::STR, TypeId::I64], TypeId::I64),
            "call2" => (1, RtOp::PluginCallI64, vec![TypeId::STR, TypeId::I64, TypeId::I64], TypeId::I64),
            "call_bytes" => (1, RtOp::PluginCallBytes, vec![TypeId::STR, ref_bytes], TypeId::BYTES),
            "call_bounded" => (1, RtOp::PluginCallBounded, vec![TypeId::STR, ref_bytes, TypeId::I64, TypeId::I64], TypeId::BYTES),
            "call_isolated" => (1, RtOp::PluginCallIsolated, vec![TypeId::STR, ref_bytes, TypeId::I64, TypeId::I64], TypeId::BYTES),
            "last_trap" => (1, RtOp::PluginLastTrap, vec![], TypeId::STR),
            _ => return None,
        };
        self.check_args_exact(method_span, mname, args, &params);
        let rm = self.make_recv_mode(need, deref_count, behind_immut, mname, recv_sp);
        self.out.meta_mut(eid).call = Some(CallKind::Rt { op, extra_const0: None, recv_mode: rm });
        Some(ret)
    }
}
