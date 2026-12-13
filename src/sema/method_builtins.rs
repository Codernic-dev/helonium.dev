// SPDX-License-Identifier: Apache-2.0

use crate::ast::ExprId;
use crate::rt::RtOp;
use crate::span::Span;

use super::checker_core::FnChecker;
use super::scope_types::{CallKind, FieldAccessInfo};
use super::types::TypeId;

impl<'a> FnChecker<'a> {
    pub(super) fn check_str_method(
        &mut self,
        eid: ExprId,
        mname: &str,
        deref_count: u8,
        behind_immut: bool,
        recv_sp: Span,
        method_span: Span,
        args: &[ExprId],
    ) -> Option<TypeId> {
        if mname == "len" {
            self.check_args_exact(method_span, "len", args, &[]);
            self.out.meta_mut(eid).field = Some(FieldAccessInfo { slot_offset: 1, deref_count });
            return Some(TypeId::I64);
        }
        self.out.uses_rt = true;
        let (op, params, ret): (RtOp, &[TypeId], TypeId) = match mname {
            "contains" => (RtOp::StrContains, &[TypeId::STR], TypeId::BOOL),
            "starts_with" => (RtOp::StrStartsWith, &[TypeId::STR], TypeId::BOOL),
            "trim" => (RtOp::StrTrim, &[], TypeId::STR),
            "parse_i64" => (RtOp::StrParseI64, &[], TypeId::I64),
            "parse_f64" => (RtOp::StrParseF64, &[], TypeId::F64),
            _ => return None,
        };
        self.check_args_exact(method_span, mname, args, params);
        let rm = self.make_recv_mode(1, deref_count, behind_immut, mname, recv_sp);
        self.out.meta_mut(eid).call = Some(CallKind::Rt { op, extra_const0: None, recv_mode: rm });
        Some(ret)
    }

    pub(super) fn check_db_method(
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
        let ref_vec_str = self.env.get_ref(TypeId::VEC_STR, false).unwrap_or(TypeId::VEC_STR);
        let sql_and_params = [TypeId::STR, ref_vec_str];
        let (need, op, params, ret): (u8, RtOp, &[TypeId], TypeId) = match mname {
            "close" => (0, RtOp::DbClose, &[], TypeId::UNIT),
            "kv_set" => (2, RtOp::DbKvSet, &[TypeId::STR, TypeId::STR], TypeId::UNIT),
            "kv_get" => (1, RtOp::DbKvGet, &[TypeId::STR], TypeId::STR),
            "kv_has" => (1, RtOp::DbKvHas, &[TypeId::STR], TypeId::BOOL),
            "kv_del" => (2, RtOp::DbKvDel, &[TypeId::STR], TypeId::BOOL),
            "exec" => (2, RtOp::DbExec, &[TypeId::STR], TypeId::I64),
            "query" => (1, RtOp::DbQuery, &[TypeId::STR], TypeId::ROWS),
            "query_json" => (1, RtOp::DbQueryJson, &[TypeId::STR], TypeId::STR),
            "begin" => (2, RtOp::DbBegin, &[], TypeId::UNIT),
            "commit" => (2, RtOp::DbCommit, &[], TypeId::UNIT),
            "rollback" => (2, RtOp::DbRollback, &[], TypeId::UNIT),
            "exec_params" => (2, RtOp::DbExecParams, &sql_and_params, TypeId::I64),
            "query_params" => (1, RtOp::DbQueryParams, &sql_and_params, TypeId::ROWS),
            _ => return None,
        };
        self.check_args_exact(method_span, mname, args, params);
        let rm = self.make_recv_mode(need, deref_count, behind_immut, mname, recv_sp);
        self.out.meta_mut(eid).call = Some(CallKind::Rt { op, extra_const0: None, recv_mode: rm });
        Some(ret)
    }

    pub(super) fn check_rows_method(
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
        let (op, params, ret): (RtOp, &[TypeId], TypeId) = match mname {
            "len" => (RtOp::RowsLen, &[], TypeId::I64),
            "get_i64" => (RtOp::RowsGetI64, &[TypeId::I64, TypeId::STR], TypeId::I64),
            "get_str" => (RtOp::RowsGetStr, &[TypeId::I64, TypeId::STR], TypeId::STR),
            _ => return None,
        };
        self.check_args_exact(method_span, mname, args, params);
        let rm = self.make_recv_mode(1, deref_count, behind_immut, mname, recv_sp);
        self.out.meta_mut(eid).call = Some(CallKind::Rt { op, extra_const0: None, recv_mode: rm });
        Some(ret)
    }
}
