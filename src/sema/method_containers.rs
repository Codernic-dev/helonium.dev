// SPDX-License-Identifier: Apache-2.0

use crate::ast::ExprId;
use crate::span::Span;

use super::checker_core::FnChecker;
use super::scope_types::CallKind;
use super::types::TypeId;

impl<'a> FnChecker<'a> {
    #[allow(clippy::too_many_arguments)]
    pub(super) fn check_option_method(
        &mut self,
        eid: ExprId,
        inner: TypeId,
        mname: &str,
        deref_count: u8,
        behind_immut: bool,
        recv_sp: Span,
        method_span: Span,
        args: &[ExprId],
    ) -> Option<TypeId> {
        if mname == "is_some" {
            self.check_args_exact(method_span, "is_some", args, &[]);
            let _ = self.make_recv_mode(1, deref_count, behind_immut, mname, recv_sp);
            self.out.meta_mut(eid).call = Some(CallKind::OptionIsSome);
            return Some(TypeId::BOOL);
        }
        if mname == "is_none" {
            self.check_args_exact(method_span, "is_none", args, &[]);
            let _ = self.make_recv_mode(1, deref_count, behind_immut, mname, recv_sp);
            self.out.meta_mut(eid).call = Some(CallKind::OptionIsNone);
            return Some(TypeId::BOOL);
        }
        if mname == "unwrap_or" {
            let _ = self.make_recv_mode(0, deref_count, behind_immut, mname, recv_sp);
            self.check_args_exact(method_span, "unwrap_or", args, &[inner]);
            self.out.meta_mut(eid).call = Some(CallKind::OptionUnwrapOr);
            return Some(inner);
        }
        None
    }

    #[allow(clippy::too_many_arguments)]
    pub(super) fn check_result_method(
        &mut self,
        eid: ExprId,
        ok: TypeId,
        _err: TypeId,
        mname: &str,
        deref_count: u8,
        behind_immut: bool,
        recv_sp: Span,
        method_span: Span,
        args: &[ExprId],
    ) -> Option<TypeId> {
        if mname == "is_ok" {
            self.check_args_exact(method_span, "is_ok", args, &[]);
            let _ = self.make_recv_mode(1, deref_count, behind_immut, mname, recv_sp);
            self.out.meta_mut(eid).call = Some(CallKind::ResultIsOk);
            return Some(TypeId::BOOL);
        }
        if mname == "is_err" {
            self.check_args_exact(method_span, "is_err", args, &[]);
            let _ = self.make_recv_mode(1, deref_count, behind_immut, mname, recv_sp);
            self.out.meta_mut(eid).call = Some(CallKind::ResultErrMethod);
            return Some(TypeId::BOOL);
        }
        if mname == "unwrap_or" {
            let _ = self.make_recv_mode(0, deref_count, behind_immut, mname, recv_sp);
            self.check_args_exact(method_span, "unwrap_or", args, &[ok]);
            self.out.meta_mut(eid).call = Some(CallKind::ResultUnwrapOr);
            return Some(ok);
        }
        None
    }
}
