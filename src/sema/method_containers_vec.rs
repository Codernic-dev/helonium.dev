// SPDX-License-Identifier: Apache-2.0

use crate::ast::ExprId;
use crate::rt::RtOp;
use crate::span::{Diagnostic, Span};

use super::checker_core::FnChecker;
use super::scope_types::CallKind;
use super::types::TypeId;

impl<'a> FnChecker<'a> {
    #[allow(clippy::too_many_arguments)]
    pub(super) fn check_vec_method_mono(
        &mut self,
        eid: ExprId,
        elem_ty: TypeId,
        mname: &str,
        deref_count: u8,
        behind_immut: bool,
        recv_sp: Span,
        method_span: Span,
        args: &[ExprId],
    ) -> Option<TypeId> {
        self.out.uses_rt = true;
        let is_prim = matches!(elem_ty, TypeId::I64 | TypeId::F64 | TypeId::BOOL | TypeId::STR);
        let is_str = elem_ty == TypeId::STR;
        if mname == "push" {
            let op = if is_str { RtOp::VecPushStr } else if is_prim { RtOp::VecPushScalar } else { RtOp::VecMultiPush };
            self.check_args_exact(method_span, "push", args, &[elem_ty]);
            let rm = self.make_recv_mode(2, deref_count, behind_immut, mname, recv_sp);
            self.out.meta_mut(eid).call = Some(CallKind::Rt { op, extra_const0: None, recv_mode: rm });
            return Some(TypeId::UNIT);
        }
        if mname == "len" {
            let op = if is_prim { RtOp::VecLen } else { RtOp::VecMultiLen };
            self.check_args_exact(method_span, mname, args, &[]);
            let rm = self.make_recv_mode(1, deref_count, behind_immut, mname, recv_sp);
            self.out.meta_mut(eid).call = Some(CallKind::Rt { op, extra_const0: None, recv_mode: rm });
            return Some(TypeId::I64);
        }
        if mname == "is_empty" {
            self.check_args_exact(method_span, mname, args, &[]);
            let rm = self.make_recv_mode(1, deref_count, behind_immut, mname, recv_sp);
            self.out.meta_mut(eid).call = Some(CallKind::Rt { op: RtOp::VecMultiIsEmpty, extra_const0: None, recv_mode: rm });
            return Some(TypeId::BOOL);
        }
        if mname == "get" {
            return self.check_vec_get_method(eid, elem_ty, mname, deref_count, behind_immut, recv_sp, method_span, args, is_prim, is_str);
        }
        self.check_vec_mut_ops(eid, elem_ty, mname, deref_count, behind_immut, recv_sp, method_span, args, is_prim)
    }

    #[allow(clippy::too_many_arguments)]
    fn check_vec_get_method(
        &mut self,
        eid: ExprId,
        elem_ty: TypeId,
        mname: &str,
        deref_count: u8,
        behind_immut: bool,
        recv_sp: Span,
        method_span: Span,
        args: &[ExprId],
        is_prim: bool,
        is_str: bool,
    ) -> Option<TypeId> {
        self.check_args_exact(method_span, "get", args, &[TypeId::I64]);
        if !self.env.is_copy(elem_ty) {
            self.diags.push(Diagnostic::error("E0507", method_span, "cannot copy non-`Copy` element out of `Vec`; use `.remove(idx)` instead").with_help("implement `#[derive(Copy)]` or remove by value"));
            return Some(TypeId::ERROR);
        }
        let op = if is_str { RtOp::VecGetStr } else if is_prim { RtOp::VecGetScalar } else { RtOp::VecMultiGet };
        let rm = self.make_recv_mode(1, deref_count, behind_immut, mname, recv_sp);
        self.out.meta_mut(eid).call = Some(CallKind::Rt { op, extra_const0: None, recv_mode: rm });
        Some(elem_ty)
    }

    #[allow(clippy::too_many_arguments)]
    fn check_vec_mut_ops(
        &mut self,
        eid: ExprId,
        elem_ty: TypeId,
        mname: &str,
        deref_count: u8,
        behind_immut: bool,
        recv_sp: Span,
        method_span: Span,
        args: &[ExprId],
        is_prim: bool,
    ) -> Option<TypeId> {
        if mname == "set" {
            self.check_args_exact(method_span, "set", args, &[TypeId::I64, elem_ty]);
            let op = if is_prim && elem_ty != TypeId::STR { RtOp::VecSetScalar } else { RtOp::VecMultiSet };
            let rm = self.make_recv_mode(2, deref_count, behind_immut, mname, recv_sp);
            self.out.meta_mut(eid).call = Some(CallKind::Rt { op, extra_const0: None, recv_mode: rm });
            return Some(TypeId::UNIT);
        }
        if mname == "pop" && is_prim && elem_ty != TypeId::STR {
            self.check_args_exact(method_span, "pop", args, &[]);
            let rm = self.make_recv_mode(2, deref_count, behind_immut, mname, recv_sp);
            self.out.meta_mut(eid).call = Some(CallKind::Rt { op: RtOp::VecPopScalar, extra_const0: None, recv_mode: rm });
            return Some(elem_ty);
        }
        self.check_vec_mut_cleanup(eid, elem_ty, mname, deref_count, behind_immut, recv_sp, method_span, args)
    }

    #[allow(clippy::too_many_arguments)]
    fn check_vec_mut_cleanup(
        &mut self,
        eid: ExprId,
        elem_ty: TypeId,
        mname: &str,
        deref_count: u8,
        behind_immut: bool,
        recv_sp: Span,
        method_span: Span,
        args: &[ExprId],
    ) -> Option<TypeId> {
        if mname == "pop_opt" {
            self.check_args_exact(method_span, "pop_opt", args, &[]);
            let opt_ty = self.env.containers.opt_tys.get(&elem_ty).copied().unwrap_or(TypeId::ERROR);
            let rm = self.make_recv_mode(2, deref_count, behind_immut, mname, recv_sp);
            self.out.meta_mut(eid).call = Some(CallKind::Rt { op: RtOp::VecMultiPopOpt, extra_const0: None, recv_mode: rm });
            return Some(opt_ty);
        }
        if mname == "remove" {
            self.check_args_exact(method_span, "remove", args, &[TypeId::I64]);
            let rm = self.make_recv_mode(2, deref_count, behind_immut, mname, recv_sp);
            self.out.meta_mut(eid).call = Some(CallKind::Rt { op: RtOp::VecMultiRemove, extra_const0: None, recv_mode: rm });
            return Some(elem_ty);
        }
        if mname == "clear" {
            self.check_args_exact(method_span, "clear", args, &[]);
            let rm = self.make_recv_mode(2, deref_count, behind_immut, mname, recv_sp);
            self.out.meta_mut(eid).call = Some(CallKind::Rt { op: RtOp::VecMultiClear, extra_const0: None, recv_mode: rm });
            return Some(TypeId::UNIT);
        }
        None
    }
}
