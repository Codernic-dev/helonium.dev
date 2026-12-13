// SPDX-License-Identifier: Apache-2.0

use crate::ast::{Expr, ExprId};
use crate::sema::{CallKind, ReceiverBorrow, Ty};
use crate::span::Span;

use super::state::{BorrowChecker, PlaceBase};

impl<'a> BorrowChecker<'a> {
    pub(super) fn check_call_like_value(
        &mut self,
        eid: ExprId,
        borrow_hold_until: u32,
        sp: Span,
    ) {
        match self.ctx.ast.expr(eid) {
            Expr::MethodCall { receiver, args, .. } => {
                self.check_method_call_value(eid, *receiver, args, borrow_hold_until, sp);
            }
            Expr::PathCall { args, .. } | Expr::Call { args, .. } => {
                let call_end = if self.ty_contains_ref(self.ctx.checked.meta(eid).ty) {
                    self.step_of(eid).max(borrow_hold_until)
                } else {
                    self.step_of(eid)
                };
                self.check_args_values(args, self.step_of(eid), call_end);
                if let Some(CallKind::ClosureCall { local_id }) = self.ctx.checked.meta(eid).call {
                    self.expire_loans(self.step_of(eid));
                    self.check_closure_callee_valid(local_id, sp);
                }
            }
            Expr::StructInit { fields, .. } => {
                let keep = self.ty_contains_ref(self.ctx.checked.meta(eid).ty);
                for (_, fe, _) in fields {
                    let fs = if keep { self.step_of(*fe).max(borrow_hold_until) } else { self.step_of(*fe) };
                    self.check_value_expr(*fe, fs);
                }
            }
            _ => {}
        }
    }

    fn check_method_call_value(
        &mut self,
        eid: ExprId,
        receiver: ExprId,
        args: &[ExprId],
        borrow_hold_until: u32,
        sp: Span,
    ) {
        if self.ctx.checked.meta(eid).field.is_some() {
            self.check_field_like_expr(eid, receiver, sp);
            return;
        }
        let ret_has_ref = self.ty_contains_ref(self.ctx.checked.meta(eid).ty);
        let call_end = if ret_has_ref {
            self.step_of(eid).max(borrow_hold_until)
        } else {
            self.step_of(eid)
        };
        self.check_args_values(args, self.step_of(eid), call_end);
        self.expire_loans(self.step_of(eid));
        self.dispatch_method_receiver_borrow(eid, receiver, call_end);
    }

    fn dispatch_method_receiver_borrow(
        &mut self,
        eid: ExprId,
        receiver: ExprId,
        call_end: u32,
    ) {
        let recv_sp = self.ctx.ast.expr_span(receiver);
        let recv_mode = self.resolve_receiver_mode(eid);
        match recv_mode {
            ReceiverBorrow::Move | ReceiverBorrow::None => {
                self.check_value_expr(receiver, call_end);
            }
            ReceiverBorrow::Shared { deref_count }
            | ReceiverBorrow::Mutable { deref_count } => {
                let is_mut = matches!(recv_mode, ReceiverBorrow::Mutable { .. });
                let recv_step = self.step_of(receiver);
                self.expire_loans(recv_step);
                if deref_count == 0 {
                    if matches!(self.analyze_place(receiver), PlaceBase::Other) {
                        self.check_value_expr(receiver, call_end);
                    } else {
                        self.create_borrow(receiver, is_mut, recv_sp, call_end);
                    }
                } else {
                    self.check_deref_receiver_reborrow(receiver, is_mut, recv_sp, call_end);
                }
            }
        }
    }

    fn resolve_receiver_mode(&self, eid: ExprId) -> ReceiverBorrow {
        match self.ctx.checked.meta(eid).call {
            Some(CallKind::UserMethod { recv_mode, .. })
            | Some(CallKind::PortMethod { recv_mode, .. })
            | Some(CallKind::Rt { recv_mode, .. })
            | Some(CallKind::HttpRespond { recv_mode, .. })
            | Some(CallKind::Intrinsic { recv_mode, .. }) => recv_mode,
            Some(CallKind::SyncClosure { .. }) => ReceiverBorrow::Shared { deref_count: 0 },
            Some(CallKind::DerivedToJson { deref_count, .. }) => {
                ReceiverBorrow::Shared { deref_count }
            }
            Some(CallKind::OptionIsSome)
            | Some(CallKind::OptionIsNone)
            | Some(CallKind::ResultIsOk)
            | Some(CallKind::ResultErrMethod) => ReceiverBorrow::Shared { deref_count: 0 },
            Some(CallKind::OptionUnwrapOr) | Some(CallKind::ResultUnwrapOr) => {
                ReceiverBorrow::Move
            }
            _ => ReceiverBorrow::None,
        }
    }

    fn try_reborrow_mut_arg(&mut self, arg: ExprId, call_end: u32) -> bool {
        if !matches!(self.ctx.ast.expr(arg), Expr::Var(_)) { return false; }
        let PlaceBase::DirectLocal(lid) = self.analyze_place(arg) else { return false; };
        let l_ty = self.ctx.checked.locals[lid.0 as usize].ty;
        let is_src_mut = matches!(
            *self.ctx.env.ty(l_ty),
            Ty::Ref { mutable: true, .. } | Ty::Slice { mutable: true, .. } | Ty::DynPort { mutable: true, .. }
        );
        if !is_src_mut { return false; }
        let target_mut = match *self.ctx.env.ty(self.ctx.checked.meta(arg).ty) {
            Ty::Ref { mutable, .. } | Ty::Slice { mutable, .. } | Ty::DynPort { mutable, .. } => mutable,
            _ => return false,
        };
        let sp = self.ctx.ast.expr_span(arg);
        self.expire_loans(self.step_of(arg));
        self.check_deref_receiver_reborrow(arg, target_mut, sp, call_end);
        true
    }

    fn is_mut_borrow_arg(&self, arg: ExprId) -> bool {
        if matches!(self.ctx.ast.expr(arg), Expr::Borrow { mutable: true, .. }) {
            return true;
        }
        matches!(
            *self.ctx.env.ty(self.ctx.checked.meta(arg).ty),
            Ty::Ref { mutable: true, .. } | Ty::Slice { mutable: true, .. } | Ty::DynPort { mutable: true, .. }
        )
    }

    fn check_args_values(&mut self, args: &[ExprId], call_step: u32, call_end: u32) {
        for &a in args {
            if !self.is_mut_borrow_arg(a) && !self.try_reborrow_mut_arg(a, call_end) {
                self.check_value_expr(a, call_end);
            }
        }
        self.expire_loans(call_step);
        for &a in args {
            if self.is_mut_borrow_arg(a) && !self.try_reborrow_mut_arg(a, call_end) {
                self.check_value_expr(a, call_end);
            }
        }
    }
}
