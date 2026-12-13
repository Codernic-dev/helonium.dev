// SPDX-License-Identifier: Apache-2.0

use crate::ast::{ExprId, TypeRef, TypeRefId};
use crate::intern::Sym;
use crate::rt::RtOp;
use crate::span::{Diagnostic, Span};

use super::checker_core::FnChecker;
use super::scope_types::{CallKind, ReceiverBorrow};
use super::types::{Ty, TypeId};

impl<'a> FnChecker<'a> {
    pub(super) fn check_builtin_core(
        &mut self,
        eid: ExprId,
        sp: Span,
        ns: Sym,
        type_arg: Option<TypeRefId>,
        member_span: Span,
        mname: &str,
        args: &[ExprId],
        expected_hint: Option<TypeId>,
    ) -> Option<TypeId> {
        let kw = &self.interner.kw;
        if ns == kw.mod_ockham { return Some(self.check_ockham_call(eid, sp, member_span, mname, args)); }
        if ns == kw.mod_dna {
            self.diags.push(Diagnostic::error("E0610", sp, "toggleable AI engine feature-plugin scheduled for v0.5"));
            return Some(TypeId::ERROR);
        }
        if ns == kw.ty_secret && mname == "seal" {
            self.check_args_exact(member_span, "Secret::seal", args, &[TypeId::STR]);
            self.out.meta_mut(eid).call = Some(CallKind::Rt { op: RtOp::SecretSeal, extra_const0: None, recv_mode: ReceiverBorrow::None });
            return Some(TypeId::SECRET_STR);
        }
        if ns == kw.mod_argon && mname == "secret_env" {
            self.check_args_exact(member_span, "argon::secret_env", args, &[TypeId::STR]);
            self.out.meta_mut(eid).call = Some(CallKind::Rt { op: RtOp::SecretEnv, extra_const0: None, recv_mode: ReceiverBorrow::None });
            return Some(TypeId::SECRET_STR);
        }
        if ns == kw.ty_plugin && mname == "load" { return Some(self.check_plugin_load(eid, sp, member_span, type_arg, args)); }
        if ns == kw.mod_plugin { return Some(self.check_plugin_guest(eid, member_span, mname, args)); }
        if ns == kw.ty_bytes { return self.check_bytes_path_call(eid, member_span, mname, args); }
        if let Some(res) = self.check_sync_path_call(eid, sp, ns, type_arg, mname, args, expected_hint) {
            return Some(res);
        }
        self.check_collection_new(eid, sp, ns, type_arg, member_span, mname, args, expected_hint)
    }

    fn check_collection_new(
        &mut self,
        eid: ExprId,
        sp: Span,
        ns: Sym,
        type_arg: Option<TypeRefId>,
        member_span: Span,
        mname: &str,
        args: &[ExprId],
        expected_hint: Option<TypeId>,
    ) -> Option<TypeId> {
        let kw = &self.interner.kw;
        if ns == kw.ty_vec && mname == "new" {
            return Some(self.check_vec_new(eid, sp, member_span, type_arg, args, expected_hint));
        }
        if ns == kw.ty_channel && mname == "new" {
            return Some(self.check_channel_new(eid, sp, member_span, type_arg, args, expected_hint));
        }
        None
    }

    fn check_ockham_call(&mut self, eid: ExprId, sp: Span, member_span: Span, mname: &str, args: &[ExprId]) -> TypeId {
        if !self.enabled_features.contains("ockham") {
            self.diags.push(Diagnostic::error("E0610", sp, "feature-plugin `ockham` is not enabled in manifest `features`"));
            return TypeId::ERROR;
        }
        let (op, params, ret): (RtOp, &[TypeId], TypeId) = match mname {
            "compress" => (RtOp::OckhamCompress, &[TypeId::STR], TypeId::STR),
            "fit_budget" => (RtOp::OckhamFitBudget, &[TypeId::STR, TypeId::I64], TypeId::STR),
            "tape_push" => (RtOp::OckhamTapePush, &[TypeId::STR], TypeId::STR),
            "stats_json" => (RtOp::OckhamStatsJson, &[], TypeId::STR),
            "reset_tape" => (RtOp::OckhamResetTape, &[], TypeId::UNIT),
            _ => {
                self.diags.push(Diagnostic::error("E0425", member_span, format!("unknown `ockham::` function `{}`", mname)));
                return TypeId::ERROR;
            }
        };
        self.check_args_exact(member_span, mname, args, params);
        self.out.meta_mut(eid).call = Some(CallKind::Rt { op, extra_const0: None, recv_mode: ReceiverBorrow::None });
        ret
    }

    fn check_plugin_load(&mut self, eid: ExprId, sp: Span, member_span: Span, type_arg: Option<TypeRefId>, args: &[ExprId]) -> TypeId {
        let port_id = type_arg.and_then(|ta| match self.ast.ty(ta) {
            TypeRef::Named(s) => self.env.lookup_port_unrestricted(self.cur_mod, *s),
            _ => None,
        });
        let pid = match port_id {
            Some(p) => p,
            None => {
                self.diags.push(Diagnostic::error("E0282", sp, "type annotations needed for `Plugin::load`: specify target port with `Plugin::<MyPort>::load(...)`"));
                return TypeId::ERROR;
            }
        };
        self.check_args_exact(member_span, "Plugin::load", args, &[TypeId::STR]);
        self.out.meta_mut(eid).call = Some(CallKind::PluginLoad { port_id: pid });
        self.env.ports[pid.0 as usize].plugin_ty
    }

    fn check_plugin_guest(&mut self, eid: ExprId, member_span: Span, mname: &str, args: &[ExprId]) -> TypeId {
        let (op, params, ret): (RtOp, &[TypeId], TypeId) = match mname {
            "method" => (RtOp::PluginGuestMethod, &[], TypeId::STR),
            "arg0" => (RtOp::PluginGuestArg0, &[], TypeId::I64),
            "arg1" => (RtOp::PluginGuestArg1, &[], TypeId::I64),
            "ret" => (RtOp::PluginGuestRet, &[TypeId::I64], TypeId::UNIT),
            "input_bytes" => (RtOp::PluginGuestInputBytes, &[], TypeId::BYTES),
            "ret_bytes" => (RtOp::PluginGuestRetBytes, &[TypeId::BYTES], TypeId::UNIT),
            "last_trap" => (RtOp::PluginLastTrap, &[], TypeId::STR),
            _ => {
                self.diags.push(Diagnostic::error("E0425", member_span, format!("unknown `plugin::` function `{}`", mname)));
                return TypeId::ERROR;
            }
        };
        self.check_args_exact(member_span, mname, args, params);
        self.out.meta_mut(eid).call = Some(CallKind::Rt { op, extra_const0: None, recv_mode: ReceiverBorrow::None });
        ret
    }

    fn check_vec_new(&mut self, eid: ExprId, sp: Span, member_span: Span, type_arg: Option<TypeRefId>, args: &[ExprId], hint: Option<TypeId>) -> TypeId {
        self.check_args_exact(member_span, "Vec::new", args, &[]);
        let vec_ty = if let Some(ta) = type_arg {
            let el = self.resolve_local_type_ref(ta);
            self.env.vec_ty_for(el).unwrap_or(TypeId::ERROR)
        } else if let Some(h) = hint {
            if matches!(self.env.ty(h), Ty::Vec(_)) { h } else { TypeId::ERROR }
        } else {
            self.diags.push(Diagnostic::error("E0282", sp, "type annotations needed for `Vec::new()`").with_help("write `let mut v: Vec<i64> = Vec::new();` or `Vec::<str>::new()`"));
            TypeId::ERROR
        };
        let elem_slots = match *self.env.ty(vec_ty) { Ty::Vec(el) => self.env.size_slots(el) as u64, _ => 1 };
        self.out.meta_mut(eid).call = Some(CallKind::Rt { op: RtOp::VecNew, extra_const0: Some(elem_slots), recv_mode: ReceiverBorrow::None });
        vec_ty
    }

    fn check_channel_new(&mut self, eid: ExprId, sp: Span, member_span: Span, type_arg: Option<TypeRefId>, args: &[ExprId], hint: Option<TypeId>) -> TypeId {
        self.check_args_exact(member_span, "Channel::new", args, &[]);
        let ch_ty = if let Some(ta) = type_arg {
            let el = self.resolve_local_type_ref(ta);
            self.env.containers.chan_tys.get(&el).copied().unwrap_or(TypeId::ERROR)
        } else if let Some(h) = hint {
            if matches!(self.env.ty(h), Ty::Channel(_)) { h } else { TypeId::ERROR }
        } else {
            self.diags.push(Diagnostic::error("E0282", sp, "type annotations needed for `Channel::new()`").with_help("write `let ch: Channel<i64> = Channel::new();`"));
            TypeId::ERROR
        };
        self.out.meta_mut(eid).call = Some(CallKind::Rt { op: RtOp::ChanNew, extra_const0: None, recv_mode: ReceiverBorrow::None });
        ch_ty
    }

    fn check_bytes_path_call(&mut self, eid: ExprId, member_span: Span, mname: &str, args: &[ExprId]) -> Option<TypeId> {
        let (op, params) = match mname {
            "new" => (RtOp::BytesNew, vec![]),
            "with_capacity" => (RtOp::BytesWithCap, vec![TypeId::I64]),
            "from_str" => (RtOp::BytesFromStr, vec![TypeId::STR]),
            "from_hex" => (RtOp::BytesFromHex, vec![TypeId::STR]),
            _ => return None,
        };
        self.check_args_exact(member_span, &format!("Bytes::{}", mname), args, &params);
        self.out.meta_mut(eid).call = Some(CallKind::Rt { op, extra_const0: None, recv_mode: ReceiverBorrow::None });
        Some(TypeId::BYTES)
    }
}
