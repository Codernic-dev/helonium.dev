// SPDX-License-Identifier: Apache-2.0

use crate::ast::ExprId;
use crate::intern::Sym;
use crate::span::{Diagnostic, Span};

use super::checker_core::FnChecker;
use super::scope_types::{CallKind, ReceiverBorrow};
use super::types::{PortId, Ty, TypeId};

impl<'a> FnChecker<'a> {
    #[allow(clippy::too_many_arguments)]
    pub(super) fn check_struct_or_enum_method(
        &mut self,
        eid: ExprId,
        base_ty: TypeId,
        method: Sym,
        mname: &str,
        deref_count: u8,
        behind_immutable_ref: bool,
        recv_sp: Span,
        method_span: Span,
        args: &[ExprId],
    ) -> Option<TypeId> {
        match *self.env.ty(base_ty) {
            Ty::Struct(sid) => {
                if mname == "to_json" && self.env.structs[sid.0 as usize].derive_json {
                    self.out.uses_rt = true;
                    self.check_args_exact(method_span, "to_json", args, &[]);
                    self.out.meta_mut(eid).call = Some(CallKind::DerivedToJson { struct_id: sid, deref_count });
                    return Some(TypeId::STR);
                }
                if let Some(&fid) = self.env.impl_fns.get(&(sid, method)) {
                    return Some(self.finish_user_method(eid, fid, deref_count, behind_immutable_ref, recv_sp, method_span, args));
                }
            }
            Ty::Enum(en_id) => {
                if let Some(&fid) = self.env.enum_impl_fns.get(&(en_id, method)) {
                    return Some(self.finish_user_method(eid, fid, deref_count, behind_immutable_ref, recv_sp, method_span, args));
                }
            }
            _ => {}
        }
        None
    }

    #[allow(clippy::too_many_arguments)]
    pub(super) fn check_dyn_port_method(
        &mut self,
        eid: ExprId,
        port_id: PortId,
        port_is_mut: bool,
        method: Sym,
        mname: &str,
        deref_count: u8,
        behind_immutable_ref: bool,
        recv_sp: Span,
        method_span: Span,
        args: &[ExprId],
    ) -> TypeId {
        let pinfo = &self.env.ports[port_id.0 as usize];
        if let Some((m_idx, pm)) = pinfo.methods.iter().enumerate().find(|(_, m)| m.name == method) {
            let mut_self = pm.mut_self;
            let params = pm.params.clone();
            let ret_ty = pm.ret_ty;
            let pname = self.interner.resolve(pinfo.name);
            if mut_self && (!port_is_mut || behind_immutable_ref) {
                self.diags.push(
                    Diagnostic::error("E0596", recv_sp, format!("cannot call `&mut self` port method `{}` through shared `&{}`", mname, pname))
                        .with_help(format!("inject or pass `&mut {}` (and ensure `&mut self` on the enclosing service method)", pname)),
                );
            }
            self.check_args_exact(method_span, mname, args, &params);
            let recv_mode = if mut_self { ReceiverBorrow::Mutable { deref_count } } else { ReceiverBorrow::Shared { deref_count } };
            self.out.meta_mut(eid).call = Some(CallKind::PortMethod { port_id, method_idx: m_idx as u32, recv_mode });
            ret_ty
        } else {
            self.unknown_method(method_span, self.env.ports[port_id.0 as usize].shared_ty, mname, args);
            TypeId::ERROR
        }
    }
}
