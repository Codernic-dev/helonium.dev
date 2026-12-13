// SPDX-License-Identifier: Apache-2.0

use crate::ast::ExprId;
use crate::intern::Sym;
use crate::span::Span;

use super::checker_core::FnChecker;
use super::types::{Ty, TypeId};

impl<'a> FnChecker<'a> {
    pub(super) fn check_method_call(
        &mut self,
        eid: ExprId,
        sp: Span,
        receiver: ExprId,
        method: Sym,
        method_span: Span,
        args: &[ExprId],
    ) -> TypeId {
        let raw_recv_ty = self.check_expr(receiver, None);
        if raw_recv_ty == TypeId::ERROR {
            for &a in args { self.check_expr(a, None); }
            return TypeId::ERROR;
        }
        let (base_ty, deref_count, behind_immut) = self.deref_method_receiver(receiver, raw_recv_ty);
        let mname = self.interner.resolve(method);
        let recv_sp = self.ast.expr_span(receiver);

        if let Some(ret) = self.check_struct_or_enum_method(eid, base_ty, method, mname, deref_count, behind_immut, recv_sp, method_span, args) {
            return ret;
        }
        if let Ty::DynPort { port_id, mutable: port_is_mut } = *self.env.ty(base_ty) {
            return self.check_dyn_port_method(eid, port_id, port_is_mut, method, mname, deref_count, behind_immut, recv_sp, method_span, args);
        }
        if let Some(ret) = self.check_builtin_methods(eid, sp, base_ty, mname, deref_count, behind_immut, recv_sp, method_span, args) {
            return ret;
        }
        if let Some(ret) = self.check_deming_methods(eid, base_ty, mname, deref_count, behind_immut, recv_sp, method_span, args) {
            return ret;
        }
        self.unknown_method(method_span, base_ty, mname, args);
        TypeId::ERROR
    }

    fn deref_method_receiver(&self, receiver: ExprId, raw_recv_ty: TypeId) -> (TypeId, u8, bool) {
        let mut base_ty = raw_recv_ty;
        let mut deref_count = 0u8;
        let mut behind_immut = self.place_behind_immutable_ref(receiver);
        while let Ty::Ref { mutable, inner } = *self.env.ty(base_ty) {
            if !mutable { behind_immut = true; }
            base_ty = inner;
            deref_count += 1;
        }
        (base_ty, deref_count, behind_immut)
    }

    #[allow(clippy::too_many_arguments)]
    fn check_builtin_methods(
        &mut self,
        eid: ExprId,
        _sp: Span,
        base_ty: TypeId,
        mname: &str,
        deref_count: u8,
        behind_immut: bool,
        recv_sp: Span,
        method_span: Span,
        args: &[ExprId],
    ) -> Option<TypeId> {
        match *self.env.ty(base_ty) {
            Ty::I8 | Ty::U8 | Ty::I32 | Ty::U32 | Ty::I64 | Ty::F32 | Ty::F64 =>
                self.check_numeric_method(eid, base_ty, mname, deref_count, method_span, args),
            Ty::Slice { elem, mutable } =>
                self.check_slice_method(eid, elem, mutable, mname, deref_count, recv_sp, method_span, args),
            Ty::Bytes => self.check_bytes_method(eid, mname, deref_count, behind_immut, recv_sp, method_span, args),
            Ty::Str => self.check_str_method(eid, mname, deref_count, behind_immut, recv_sp, method_span, args),
            Ty::Vec(el) => self.check_vec_method_mono(eid, el, mname, deref_count, behind_immut, recv_sp, method_span, args),
            Ty::Map { key, val } => self.check_map_method(eid, key, val, mname, deref_count, behind_immut, recv_sp, method_span, args),
            Ty::Set(key) => self.check_set_method(eid, key, mname, deref_count, behind_immut, recv_sp, method_span, args),
            Ty::Option(inner) => self.check_option_method(eid, inner, mname, deref_count, behind_immut, recv_sp, method_span, args),
            Ty::Result { ok, err } => self.check_result_method(eid, ok, err, mname, deref_count, behind_immut, recv_sp, method_span, args),
            Ty::Db => self.check_db_method(eid, mname, deref_count, behind_immut, recv_sp, method_span, args),
            Ty::Rows => self.check_rows_method(eid, mname, deref_count, behind_immut, recv_sp, method_span, args),
            Ty::Json => self.check_json_method(eid, mname, deref_count, behind_immut, recv_sp, method_span, args),
            Ty::Server | Ty::Request | Ty::HttpResp | Ty::SseSink => self.check_http_type_method(eid, base_ty, mname, super::method_builtins_net_ext::NetRecv { deref_count, behind_immut, recv_sp }, method_span, args),
            Ty::Task(ret_ty) => self.check_task_method(eid, ret_ty, mname, deref_count, behind_immut, recv_sp, method_span, args),
            Ty::Channel(el) => self.check_channel_method(eid, el, mname, deref_count, method_span, args),
            Ty::Shared(el) | Ty::Mutex(el) | Ty::RwLock(el) => self.check_sync_method(eid, base_ty, el, mname, deref_count, method_span, args),
            Ty::AiModel => self.check_ai_method(eid, mname, deref_count, behind_immut, recv_sp, method_span, args),
            Ty::SecretStr => self.check_secret_method(eid, mname, deref_count, behind_immut, recv_sp, method_span, args),
            Ty::MmapRegion | Ty::ShmRegion => self.check_region_method(eid, matches!(self.env.ty(base_ty), Ty::ShmRegion), mname, deref_count, behind_immut, recv_sp, method_span, args),
            Ty::Plugin(_) => self.check_plugin_method(eid, mname, deref_count, behind_immut, recv_sp, method_span, args),
            _ => None,
        }
    }
}
