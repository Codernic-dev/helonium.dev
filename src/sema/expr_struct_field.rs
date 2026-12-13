// SPDX-License-Identifier: Apache-2.0

use crate::ast::ExprId;
use crate::intern::Sym;
use crate::span::{Diagnostic, Span};

use super::checker_core::FnChecker;
use super::scope_types::FieldAccessInfo;
use super::types::{Ty, TypeId};

impl<'a> FnChecker<'a> {
    pub(super) fn check_var_expr(&mut self, eid: ExprId, sp: Span, sym: Sym) -> TypeId {
        if let Some(lid) = self.lookup_with_captures(sym) {
            self.out.meta_mut(eid).local = Some(lid);
            self.out.locals[lid.0 as usize].ty
        } else {
            self.diags.push(Diagnostic::error("E0425", sp, format!("cannot find value `{}` in this scope", self.interner.resolve(sym))));
            TypeId::ERROR
        }
    }

    pub(super) fn check_field_expr(&mut self, eid: ExprId, sp: Span, base: ExprId, field: Sym) -> TypeId {
        let mut cur_ty = self.check_expr(base, None);
        let mut deref_count = 0u8;
        while let Ty::Ref { inner, .. } = *self.env.ty(cur_ty) {
            cur_ty = inner;
            deref_count += 1;
        }
        match *self.env.ty(cur_ty) {
            Ty::Error => TypeId::ERROR,
            Ty::HttpResp => self.check_http_resp_field(eid, sp, field, deref_count),
            Ty::Struct(sid) => {
                let sinfo = &self.env.structs[sid.0 as usize];
                if let Some(finfo) = sinfo.fields.iter().find(|f| f.name == field) {
                    self.out.meta_mut(eid).field = Some(FieldAccessInfo { slot_offset: finfo.slot_offset, deref_count });
                    finfo.ty
                } else {
                    self.diags.push(Diagnostic::error("E0609", sp, format!("no field `{}` on type `{}`", self.interner.resolve(field), self.interner.resolve(sinfo.name))));
                    TypeId::ERROR
                }
            }
            _ => {
                self.diags.push(Diagnostic::error("E0609", sp, format!("type `{}` has no fields", self.env.format_ty(cur_ty, self.interner))));
                TypeId::ERROR
            }
        }
    }

    fn check_http_resp_field(&mut self, eid: ExprId, sp: Span, field: Sym, deref_count: u8) -> TypeId {
        let fname = self.interner.resolve(field);
        match fname {
            "status" => {
                self.out.meta_mut(eid).field = Some(FieldAccessInfo { slot_offset: 0, deref_count });
                TypeId::I64
            }
            "body" => {
                self.out.meta_mut(eid).field = Some(FieldAccessInfo { slot_offset: 1, deref_count });
                TypeId::STR
            }
            _ => {
                self.diags.push(Diagnostic::error("E0609", sp, format!("no field `{}` on `HttpResponse`", fname)));
                TypeId::ERROR
            }
        }
    }

    pub(super) fn check_struct_init_expr(&mut self, _eid: ExprId, sp: Span, name: Sym, fields: &[(Sym, ExprId, Span)]) -> TypeId {
        let Some(sid) = self.env.lookup_struct_unrestricted(self.cur_mod, name) else {
            self.diags.push(Diagnostic::error("E0422", sp, format!("cannot find struct `{}` in this scope", self.interner.resolve(name))));
            return TypeId::ERROR;
        };
        let sinfo = &self.env.structs[sid.0 as usize];
        if sinfo.is_service && sinfo.mod_id != self.cur_mod {
            let sname = self.interner.resolve(name);
            self.diags.push(
                Diagnostic::error("O305", sp, format!("Oracle IoC Violation: service `{}` must be constructed via `{}::wire(...)` rather than direct struct literal", sname, sname))
                    .with_help(format!("use `{}::wire(...)` to inject port adapters", sname)),
            );
        }
        self.check_struct_init_fields(sp, name, sid, fields);
        sinfo.ty_id
    }

    fn check_struct_init_fields(&mut self, sp: Span, name: Sym, sid: super::types::StructId, fields: &[(Sym, ExprId, Span)]) {
        let sinfo = &self.env.structs[sid.0 as usize];
        let mut seen = vec![false; sinfo.fields.len()];
        for (fname, fexpr, fsp) in fields {
            let finfo_opt = sinfo.fields.iter().enumerate().find(|(_, f)| f.name == *fname);
            let hint = finfo_opt.map(|(_, f)| f.ty);
            let got_ty = self.check_expr(*fexpr, hint);
            if let Some((idx, finfo)) = finfo_opt {
                if seen[idx] {
                    self.diags.push(Diagnostic::error("E0062", *fsp, format!("field `{}` specified more than once", self.interner.resolve(*fname))));
                }
                seen[idx] = true;
                if !self.unify(finfo.ty, got_ty) { self.type_mismatch(self.ast.expr_span(*fexpr), finfo.ty, got_ty); }
            } else {
                self.diags.push(Diagnostic::error("E0560", *fsp, format!("struct `{}` has no field named `{}`", self.interner.resolve(name), self.interner.resolve(*fname))));
            }
        }
        for (idx, &was_seen) in seen.iter().enumerate() {
            if !was_seen {
                self.diags.push(Diagnostic::error("E0063", sp, format!("missing field `{}` in initializer of `{}`", self.interner.resolve(sinfo.fields[idx].name), self.interner.resolve(name))));
            }
        }
    }
}
