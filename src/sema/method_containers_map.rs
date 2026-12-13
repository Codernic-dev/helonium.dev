// SPDX-License-Identifier: Apache-2.0

use crate::ast::ExprId;
use crate::rt::RtOp;
use crate::span::{Diagnostic, Span};

use super::checker_core::FnChecker;
use super::scope_types::CallKind;
use super::types::TypeId;

pub fn key_kind(key: TypeId) -> u64 {
    match key {
        TypeId::BOOL => 1,
        TypeId::STR => 2,
        TypeId::BYTES => 3,
        _ => 0,
    }
}

impl<'a> FnChecker<'a> {
    #[allow(clippy::too_many_arguments)]
    pub(super) fn check_map_method(
        &mut self,
        eid: ExprId,
        key: TypeId,
        val: TypeId,
        mname: &str,
        deref_count: u8,
        behind_immut: bool,
        recv_sp: Span,
        method_span: Span,
        args: &[ExprId],
    ) -> Option<TypeId> {
        self.out.uses_rt = true;
        let kk = key_kind(key);
        if mname == "insert" {
            self.check_args_exact(method_span, "insert", args, &[key, val]);
            let rm = self.make_recv_mode(2, deref_count, behind_immut, mname, recv_sp);
            self.out.meta_mut(eid).call = Some(CallKind::Rt { op: RtOp::MapInsert, extra_const0: Some(kk), recv_mode: rm });
            return Some(TypeId::UNIT);
        }
        if mname == "get" {
            self.check_args_exact(method_span, "get", args, &[key]);
            if !self.env.is_copy(val) {
                self.diags.push(Diagnostic::error("E0507", method_span, "cannot borrow non-`Copy` value out of `Map`; use `.remove(k)` instead").with_help("implement `#[derive(Copy)]` or remove by value"));
                return Some(TypeId::ERROR);
            }
            let opt_v = self.env.containers.opt_tys.get(&val).copied().unwrap_or(TypeId::ERROR);
            let rm = self.make_recv_mode(1, deref_count, behind_immut, mname, recv_sp);
            self.out.meta_mut(eid).call = Some(CallKind::Rt { op: RtOp::MapGet, extra_const0: Some(kk), recv_mode: rm });
            return Some(opt_v);
        }
        self.check_map_extra_methods(eid, key, val, mname, deref_count, behind_immut, recv_sp, method_span, args)
    }

    #[allow(clippy::too_many_arguments)]
    fn check_map_extra_methods(
        &mut self,
        eid: ExprId,
        key: TypeId,
        val: TypeId,
        mname: &str,
        deref_count: u8,
        behind_immut: bool,
        recv_sp: Span,
        method_span: Span,
        args: &[ExprId],
    ) -> Option<TypeId> {
        let kk = key_kind(key);
        if mname == "remove" {
            self.check_args_exact(method_span, "remove", args, &[key]);
            let opt_v = self.env.containers.opt_tys.get(&val).copied().unwrap_or(TypeId::ERROR);
            let rm = self.make_recv_mode(2, deref_count, behind_immut, mname, recv_sp);
            self.out.meta_mut(eid).call = Some(CallKind::Rt { op: RtOp::MapRemove, extra_const0: Some(kk), recv_mode: rm });
            return Some(opt_v);
        }
        self.check_map_inspect(eid, key, mname, deref_count, behind_immut, recv_sp, method_span, args, kk)
    }

    #[allow(clippy::too_many_arguments)]
    fn check_map_inspect(
        &mut self,
        eid: ExprId,
        key: TypeId,
        mname: &str,
        deref_count: u8,
        behind_immut: bool,
        recv_sp: Span,
        method_span: Span,
        args: &[ExprId],
        kk: u64,
    ) -> Option<TypeId> {
        if mname == "contains_key" {
            self.check_args_exact(method_span, "contains_key", args, &[key]);
            let rm = self.make_recv_mode(1, deref_count, behind_immut, mname, recv_sp);
            self.out.meta_mut(eid).call = Some(CallKind::Rt { op: RtOp::MapContainsKey, extra_const0: Some(kk), recv_mode: rm });
            return Some(TypeId::BOOL);
        }
        if mname == "len" {
            self.check_args_exact(method_span, mname, args, &[]);
            let rm = self.make_recv_mode(1, deref_count, behind_immut, mname, recv_sp);
            self.out.meta_mut(eid).call = Some(CallKind::Rt { op: RtOp::MapLen, extra_const0: None, recv_mode: rm });
            return Some(TypeId::I64);
        }
        if mname == "is_empty" {
            self.check_args_exact(method_span, mname, args, &[]);
            let rm = self.make_recv_mode(1, deref_count, behind_immut, mname, recv_sp);
            self.out.meta_mut(eid).call = Some(CallKind::Rt { op: RtOp::MapIsEmpty, extra_const0: None, recv_mode: rm });
            return Some(TypeId::BOOL);
        }
        if mname == "keys" {
            self.check_args_exact(method_span, "keys", args, &[]);
            let vec_k = self.env.containers.vec_tys.get(&key).copied().unwrap_or(TypeId::ERROR);
            let rm = self.make_recv_mode(1, deref_count, behind_immut, mname, recv_sp);
            self.out.meta_mut(eid).call = Some(CallKind::Rt { op: RtOp::MapKeys, extra_const0: Some(kk), recv_mode: rm });
            return Some(vec_k);
        }
        None
    }

    #[allow(clippy::too_many_arguments)]
    pub(super) fn check_set_method(
        &mut self,
        eid: ExprId,
        key: TypeId,
        mname: &str,
        deref_count: u8,
        behind_immut: bool,
        recv_sp: Span,
        method_span: Span,
        args: &[ExprId],
    ) -> Option<TypeId> {
        self.out.uses_rt = true;
        let kk = key_kind(key);
        if mname == "insert" {
            self.check_args_exact(method_span, "insert", args, &[key]);
            let rm = self.make_recv_mode(2, deref_count, behind_immut, mname, recv_sp);
            self.out.meta_mut(eid).call = Some(CallKind::Rt { op: RtOp::SetInsert, extra_const0: Some(kk), recv_mode: rm });
            return Some(TypeId::BOOL);
        }
        if mname == "remove" {
            self.check_args_exact(method_span, "remove", args, &[key]);
            let rm = self.make_recv_mode(2, deref_count, behind_immut, mname, recv_sp);
            self.out.meta_mut(eid).call = Some(CallKind::Rt { op: RtOp::SetRemove, extra_const0: Some(kk), recv_mode: rm });
            return Some(TypeId::BOOL);
        }
        self.check_set_query(eid, key, kk, mname, deref_count, behind_immut, recv_sp, method_span, args)
    }

    #[allow(clippy::too_many_arguments)]
    fn check_set_query(
        &mut self,
        eid: ExprId,
        key: TypeId,
        kk: u64,
        mname: &str,
        deref_count: u8,
        behind_immut: bool,
        recv_sp: Span,
        method_span: Span,
        args: &[ExprId],
    ) -> Option<TypeId> {
        if mname == "contains" {
            self.check_args_exact(method_span, "contains", args, &[key]);
            let rm = self.make_recv_mode(1, deref_count, behind_immut, mname, recv_sp);
            self.out.meta_mut(eid).call = Some(CallKind::Rt { op: RtOp::SetContains, extra_const0: Some(kk), recv_mode: rm });
            return Some(TypeId::BOOL);
        }
        if mname == "len" {
            self.check_args_exact(method_span, mname, args, &[]);
            let rm = self.make_recv_mode(1, deref_count, behind_immut, mname, recv_sp);
            self.out.meta_mut(eid).call = Some(CallKind::Rt { op: RtOp::SetLen, extra_const0: None, recv_mode: rm });
            return Some(TypeId::I64);
        }
        if mname == "is_empty" {
            self.check_args_exact(method_span, mname, args, &[]);
            let rm = self.make_recv_mode(1, deref_count, behind_immut, mname, recv_sp);
            self.out.meta_mut(eid).call = Some(CallKind::Rt { op: RtOp::SetIsEmpty, extra_const0: None, recv_mode: rm });
            return Some(TypeId::BOOL);
        }
        None
    }
}
