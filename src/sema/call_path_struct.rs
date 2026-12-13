// SPDX-License-Identifier: Apache-2.0

use crate::ast::{ExprId, ModId};
use crate::intern::Sym;
use crate::span::{Diagnostic, Span};

use super::checker_core::FnChecker;
use super::scope_types::{CallKind, ReceiverBorrow};
use super::types::{StructId, TypeId};

impl<'a> FnChecker<'a> {
    pub(super) fn check_path_call_struct(
        &mut self,
        eid: ExprId,
        _sp: Span,
        ns: Sym,
        member: Sym,
        member_span: Span,
        args: &[ExprId],
        sid: StructId,
    ) -> TypeId {
        let sinfo = &self.env.structs[sid.0 as usize];
        if member == self.interner.kw.fn_wire && sinfo.is_service {
            let exp: Vec<TypeId> = sinfo.fields.iter().map(|f| f.ty).collect();
            let wire_name = format!("{}::wire", self.interner.resolve(ns));
            self.check_args_exact(member_span, &wire_name, args, &exp);
            self.out.meta_mut(eid).call = Some(CallKind::ServiceWire { struct_id: sid });
            return sinfo.ty_id;
        }
        if let Some(ret) = self.check_derive_json_call(eid, ns, member, member_span, args, sid) {
            return ret;
        }
        if let Some(ret) = self.check_struct_assoc_method(eid, ns, member, member_span, args, sid) {
            return ret;
        }
        for &a in args { self.check_expr(a, None); }
        self.diags.push(Diagnostic::error(
            "E0599",
            member_span,
            format!("no associated function `{}` found on `{}`", self.interner.resolve(member), self.interner.resolve(ns)),
        ));
        TypeId::ERROR
    }

    fn check_derive_json_call(
        &mut self,
        eid: ExprId,
        ns: Sym,
        member: Sym,
        ms: Span,
        args: &[ExprId],
        sid: StructId,
    ) -> Option<TypeId> {
        let sinfo = &self.env.structs[sid.0 as usize];
        if !sinfo.derive_json { return None; }
        if member == self.interner.kw.fn_schema {
            let name = format!("{}::schema", self.interner.resolve(ns));
            self.check_args_exact(ms, &name, args, &[]);
            self.out.meta_mut(eid).call = Some(CallKind::JsonSchema { struct_id: sid });
            return Some(TypeId::STR);
        }
        if self.interner.resolve(member) == "from_json" {
            let name = format!("{}::from_json", self.interner.resolve(ns));
            self.check_args_exact(ms, &name, args, &[TypeId::STR]);
            self.out.meta_mut(eid).call = Some(CallKind::Rt {
                op: crate::rt::RtOp::JsonParse,
                extra_const0: None,
                recv_mode: ReceiverBorrow::None,
            });
            return Some(TypeId::JSON);
        }
        None
    }

    fn check_struct_assoc_method(
        &mut self,
        eid: ExprId,
        ns: Sym,
        member: Sym,
        member_span: Span,
        args: &[ExprId],
        sid: StructId,
    ) -> Option<TypeId> {
        let &fid = self.env.impl_fns.get(&(sid, member))?;
        let sig = &self.env.funcs[fid.0 as usize];
        if !sig.is_pub && sig.mod_id != self.cur_mod {
            self.diags.push(Diagnostic::error(
                "E0603",
                member_span,
                format!("associated function `{}::{}` is private", self.interner.resolve(ns), self.interner.resolve(member)),
            ));
        }
        if sig.has_self {
            self.diags.push(Diagnostic::error(
                "E0061",
                member_span,
                format!("`{}::{}` is a method taking `self`; call it as `value.{}(...)`",
                    self.interner.resolve(ns), self.interner.resolve(member), self.interner.resolve(member)),
            ));
            return Some(TypeId::ERROR);
        }
        let exp: Vec<TypeId> = sig.params.iter().map(|p| p.1).collect();
        self.check_args_exact(member_span, &sig.ir_name, args, &exp);
        self.out.meta_mut(eid).call = Some(CallKind::User(fid));
        Some(sig.ret_ty)
    }

    pub(super) fn check_submod_call(
        &mut self,
        eid: ExprId,
        ns: Sym,
        member: Sym,
        member_span: Span,
        args: &[ExprId],
        target_mod: ModId,
    ) -> TypeId {
        if let Some(&(fid, is_pub, orig_mod)) = self.env.mod_scopes[target_mod.0 as usize].funcs.get(&member) {
            if !is_pub && orig_mod != self.cur_mod && target_mod != self.cur_mod {
                self.diags.push(
                    Diagnostic::error("E0603", member_span, format!("function `{}::{}` is private", self.interner.resolve(ns), self.interner.resolve(member)))
                        .with_help("mark the function `pub fn` in its module"),
                );
            }
            let sig = &self.env.funcs[fid.0 as usize];
            let exp: Vec<TypeId> = sig.params.iter().map(|p| p.1).collect();
            self.check_args_exact(member_span, &sig.ir_name, args, &exp);
            self.out.meta_mut(eid).call = Some(CallKind::User(fid));
            sig.ret_ty
        } else {
            for &a in args { self.check_expr(a, None); }
            self.diags.push(Diagnostic::error(
                "E0425",
                member_span,
                format!("cannot find function `{}` in module `{}`", self.interner.resolve(member), self.interner.resolve(ns)),
            ));
            TypeId::ERROR
        }
    }
}
