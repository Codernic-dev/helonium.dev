// SPDX-License-Identifier: Apache-2.0

use crate::ast::ExprId;
use crate::intern::Sym;
use crate::span::{Diagnostic, Span};

use super::checker_core::FnChecker;
use super::scope_types::CallKind;
use super::types::{EnumId, TypeId};

impl<'a> FnChecker<'a> {
    pub(super) fn check_path_call_enum(
        &mut self,
        eid: ExprId,
        sp: Span,
        ns: Sym,
        member: Sym,
        member_span: Span,
        has_parens: bool,
        args: &[ExprId],
        en_id: EnumId,
    ) -> TypeId {
        let einfo = &self.env.enums[en_id.0 as usize];
        if let Some(vinfo) = einfo.variants.iter().find(|v| v.name == member) {
            self.out.meta_mut(eid).enum_init = Some((en_id, vinfo.tag));
            self.check_enum_variant_args(sp, ns, member, vinfo.payload, has_parens, args);
            return einfo.ty_id;
        }
        if has_parens {
            if let Some(ret) = self.check_enum_assoc_fn(eid, ns, member, member_span, args, en_id) {
                return ret;
            }
        }
        self.diags.push(Diagnostic::error(
            "E0599",
            member_span,
            format!("no variant or associated function `{}` on enum `{}`", self.interner.resolve(member), self.interner.resolve(ns)),
        ));
        TypeId::ERROR
    }

    fn check_enum_variant_args(
        &mut self,
        sp: Span,
        ns: Sym,
        member: Sym,
        payload: Option<TypeId>,
        has_parens: bool,
        args: &[ExprId],
    ) {
        match (payload, has_parens, args.len()) {
            (Some(exp_ty), true, 1) => {
                let got = self.check_expr(args[0], Some(exp_ty));
                if !self.unify(exp_ty, got) {
                    self.type_mismatch(self.ast.expr_span(args[0]), exp_ty, got);
                }
            }
            (Some(exp_ty), _, _) => {
                for &a in args { self.check_expr(a, None); }
                self.diags.push(Diagnostic::error(
                    "E0061",
                    sp,
                    format!("enum variant `{}::{}` expects 1 payload of type `{}`",
                        self.interner.resolve(ns), self.interner.resolve(member), self.env.format_ty(exp_ty, self.interner)),
                ));
            }
            (None, false, 0) => {}
            (None, true, _) => {
                for &a in args { self.check_expr(a, None); }
                self.diags.push(Diagnostic::error(
                    "E0061",
                    sp,
                    format!("enum variant `{}::{}` takes no payload", self.interner.resolve(ns), self.interner.resolve(member)),
                ));
            }
            _ => {}
        }
    }

    fn check_enum_assoc_fn(
        &mut self,
        eid: ExprId,
        ns: Sym,
        member: Sym,
        member_span: Span,
        args: &[ExprId],
        en_id: EnumId,
    ) -> Option<TypeId> {
        let &fid = self.env.enum_impl_fns.get(&(en_id, member))?;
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
}
