// SPDX-License-Identifier: Apache-2.0

use crate::ast::{Expr, ExprId, TypeRefId};
use crate::intern::Sym;
use crate::rt::RtOp;
use crate::span::{Diagnostic, Span};

use super::checker_core::FnChecker;
use super::closure::ClosureHint;
use super::closure_types::with_active_ctx;
use super::scope_types::{CallKind, ReceiverBorrow};
use super::types::{Ty, TypeId};

#[derive(Copy, Clone, Debug, PartialEq, Eq)]
pub(super) enum SyncKind { Shared, Mutex, RwLock }

impl<'a> FnChecker<'a> {
    pub(super) fn check_sync_path_call(
        &mut self,
        eid: ExprId,
        sp: Span,
        ns: Sym,
        type_arg: Option<TypeRefId>,
        mname: &str,
        args: &[ExprId],
        hint: Option<TypeId>,
    ) -> Option<TypeId> {
        let kw = &self.interner.kw;
        if ns == kw.ty_channel && mname == "bounded" {
            return Some(self.check_channel_bounded(eid, sp, type_arg, args, hint));
        }
        let kind = if ns == kw.ty_shared { 0 } else if ns == kw.ty_mutex { 1 } else if ns == kw.ty_rwlock { 2 } else { return None };
        if mname != "new" { return None; }
        self.out.uses_rt = true;
        if args.len() != 1 {
            self.diags.push(Diagnostic::error("E0061", sp, "`new` expects 1 argument"));
            return Some(TypeId::ERROR);
        }
        let ta_inner = type_arg.map(|t| self.resolve_local_type_ref(t));
        let val_ty = self.check_expr(args[0], ta_inner);
        let inner = ta_inner.unwrap_or(val_ty);
        let res_ty = match kind {
            0 => self.env.containers.sync.shared_tys.get(&inner).copied(),
            1 => self.env.containers.sync.mutex_tys.get(&inner).copied(),
            _ => self.env.containers.sync.rwlock_tys.get(&inner).copied(),
        }.unwrap_or(TypeId::ERROR);
        let op = match kind { 0 => RtOp::SharedNew, 1 => RtOp::MutexNew, _ => RtOp::RwLockNew };
        self.out.meta_mut(eid).call = Some(CallKind::Rt { op, extra_const0: None, recv_mode: ReceiverBorrow::None });
        Some(res_ty)
    }

    fn check_channel_bounded(
        &mut self, eid: ExprId, sp: Span, type_arg: Option<TypeRefId>, args: &[ExprId], hint: Option<TypeId>,
    ) -> TypeId {
        self.out.uses_rt = true;
        self.check_args_exact(sp, "Channel::bounded", args, &[TypeId::I64]);
        let ch_ty = if let Some(ta) = type_arg {
            let el = self.resolve_local_type_ref(ta);
            self.env.containers.chan_tys.get(&el).copied().unwrap_or(TypeId::ERROR)
        } else if let Some(h) = hint.filter(|h| matches!(self.env.ty(*h), Ty::Channel(_))) {
            h
        } else {
            self.diags.push(Diagnostic::error("E0282", sp, "type annotations needed for `Channel::bounded(...)`"));
            TypeId::ERROR
        };
        self.out.meta_mut(eid).call = Some(CallKind::Rt { op: RtOp::ChanBounded, extra_const0: None, recv_mode: ReceiverBorrow::None });
        ch_ty
    }

    pub(super) fn check_sync_method(
        &mut self, eid: ExprId, base_ty: TypeId, inner: TypeId,
        mname: &str, deref_count: u8, method_span: Span, args: &[ExprId],
    ) -> Option<TypeId> {
        self.out.uses_rt = true;
        let kind = match self.env.ty(base_ty) {
            Ty::Mutex(_) => SyncKind::Mutex,
            Ty::RwLock(_) => SyncKind::RwLock,
            _ => SyncKind::Shared,
        };
        let rb = ReceiverBorrow::Shared { deref_count };
        match mname {
            "clone" => {
                self.check_args_exact(method_span, mname, args, &[]);
                let op = match kind { SyncKind::Shared => RtOp::SharedClone, SyncKind::Mutex => RtOp::MutexClone, SyncKind::RwLock => RtOp::RwLockClone };
                self.out.meta_mut(eid).call = Some(CallKind::Rt { op, extra_const0: None, recv_mode: rb });
                Some(base_ty)
            }
            "get" => {
                self.check_args_exact(method_span, mname, args, &[]);
                let op = match kind { SyncKind::Shared => RtOp::SharedGet, SyncKind::Mutex => RtOp::MutexGet, SyncKind::RwLock => RtOp::RwLockGet };
                self.out.meta_mut(eid).call = Some(CallKind::Rt { op, extra_const0: None, recv_mode: rb });
                Some(inner)
            }
            "set" => {
                self.check_args_exact(method_span, mname, args, &[inner]);
                let op = match kind { SyncKind::Shared => RtOp::SharedSet, SyncKind::Mutex => RtOp::MutexSet, SyncKind::RwLock => RtOp::RwLockSet };
                self.out.meta_mut(eid).call = Some(CallKind::Rt { op, extra_const0: None, recv_mode: rb });
                Some(TypeId::UNIT)
            }
            "with" if kind != SyncKind::RwLock => {
                let op = if kind == SyncKind::Mutex { RtOp::MutexWith } else { RtOp::SharedWith };
                Some(self.check_lock_closure_call(eid, method_span, inner, true, op, args))
            }
            "read" if kind == SyncKind::RwLock => Some(self.check_lock_closure_call(eid, method_span, inner, false, RtOp::RwLockRead, args)),
            "write" if kind == SyncKind::RwLock => Some(self.check_lock_closure_call(eid, method_span, inner, true, RtOp::RwLockWrite, args)),
            _ => self.check_sync_ext_method(eid, inner, kind, mname, rb, method_span, args),
        }
    }

    fn check_sync_ext_method(
        &mut self, eid: ExprId, inner: TypeId, kind: SyncKind, mname: &str,
        rb: ReceiverBorrow, method_span: Span, args: &[ExprId],
    ) -> Option<TypeId> {
        let opt_inner = self.env.containers.opt_tys.get(&inner).copied().unwrap_or(TypeId::ERROR);
        let (op, params, ret): (RtOp, &[TypeId], TypeId) = match (kind, mname) {
            (SyncKind::Shared, "strong_count") => (RtOp::SharedStrongCount, &[], TypeId::I64),
            (SyncKind::RwLock, "try_read") => (RtOp::RwLockTryRead, &[], opt_inner),
            (SyncKind::RwLock, "try_write") => (RtOp::RwLockTryWrite, &[inner], TypeId::BOOL),
            (SyncKind::Mutex, "swap") => (RtOp::MutexSwap, &[inner], inner),
            (SyncKind::Mutex, "try_get") => (RtOp::MutexTryGet, &[], opt_inner),
            (SyncKind::Mutex, "is_poisoned") => (RtOp::MutexIsPoisoned, &[], TypeId::BOOL),
            (SyncKind::Mutex, "fetch_add") => (RtOp::MutexFetchAdd, &[TypeId::I64], TypeId::I64),
            _ => return None,
        };
        self.check_args_exact(method_span, mname, args, params);
        self.out.meta_mut(eid).call = Some(CallKind::Rt { op, extra_const0: None, recv_mode: rb });
        Some(ret)
    }

    pub(super) fn check_lock_closure_call(
        &mut self,
        eid: ExprId,
        sp: Span,
        param_inner: TypeId,
        is_mut: bool,
        op: RtOp,
        args: &[ExprId],
    ) -> TypeId {
        if args.len() != 1 {
            self.diags.push(Diagnostic::error("E0061", sp, "expected 1 closure argument"));
            return TypeId::ERROR;
        }
        let param_ty = if op == RtOp::HttpServerServeWorkers {
            param_inner
        } else {
            self.env.get_ref(param_inner, is_mut).unwrap_or(TypeId::ERROR)
        };
        let ret_ty = self.check_callback_arg(args[0], &[param_ty], op == RtOp::HttpServerServeWorkers, sp);
        self.out.meta_mut(eid).call = Some(CallKind::SyncClosure { op });
        ret_ty
    }

    pub(super) fn check_callback_arg(&mut self, arg: ExprId, expected_params: &[TypeId], need_send: bool, sp: Span) -> TypeId {
        let cty = if matches!(self.ast.expr(arg), Expr::Closure { .. }) {
            let hint = ClosureHint { params: Some(expected_params), ret: None };
            let t = self.check_closure_expr(arg, self.ast.expr_span(arg), hint, None);
            self.out.meta_mut(arg).ty = t;
            t
        } else {
            self.check_expr(arg, None)
        };
        if need_send {
            if let Some(cid) = self.out.meta(arg).closure_id {
                self.validate_closure_send(cid, sp);
            }
        }
        if let Some(cid) = self.out.meta(arg).closure_id {
            return with_active_ctx(|ctx| ctx.table.defs.get(cid as usize).map(|d| d.ret_ty)).flatten().unwrap_or(TypeId::UNIT);
        }
        if let Ty::Fn { params, ret } = self.env.ty(cty) {
            if params.as_slice() != expected_params {
                self.diags.push(Diagnostic::error("E0308", sp, "callback parameter types do not match"));
            }
            return *ret;
        }
        if let Some(lid) = self.out.meta(arg).local {
            if let Some((ps, rt)) = with_active_ctx(|ctx| ctx.table.local_sigs.get(&lid).cloned()).flatten() {
                if ps.as_slice() != expected_params {
                    self.diags.push(Diagnostic::error("E0308", sp, "callback parameter types do not match"));
                }
                return rt;
            }
        }
        self.diags.push(Diagnostic::error("E0308", sp, "expected closure argument"));
        TypeId::ERROR
    }
}
