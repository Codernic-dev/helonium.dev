// SPDX-License-Identifier: Apache-2.0

use crate::ast::{ExprId, MatchArm, Pattern};
use crate::intern::Sym;
use crate::span::{Diagnostic, Span};

use super::checker_core::FnChecker;
use super::types::{Ty, TypeId};

impl<'a> FnChecker<'a> {
    pub(super) fn check_match(&mut self, eid: ExprId, sp: Span, scrutinee: ExprId, arms: &[MatchArm]) -> TypeId {
        let mut scr_ty = self.check_expr(scrutinee, None);
        if let Ty::Ref { inner, .. } = *self.env.ty(scr_ty) {
            scr_ty = inner;
        }
        let mut has_wildcard = false;
        let mut covered_bool = [false; 2];
        let mut covered_variants = match *self.env.ty(scr_ty) {
            Ty::Enum(en_id) => vec![false; self.env.enums[en_id.0 as usize].variants.len()],
            Ty::Option(_) | Ty::Result { .. } => vec![false; 2],
            _ => Vec::new(),
        };

        let mut res_ty: Option<TypeId> = None;
        for (arm_idx, arm) in arms.iter().enumerate() {
            let arm_ty = self.check_match_arm(eid, arm_idx, arm, scr_ty, &mut has_wildcard, &mut covered_bool, &mut covered_variants, res_ty);
            res_ty = match res_ty {
                None => Some(arm_ty),
                Some(prev) => {
                    if let Some(joined) = self.join_types(prev, arm_ty) {
                        Some(joined)
                    } else {
                        self.type_mismatch(self.ast.expr_span(arm.body), prev, arm_ty);
                        Some(TypeId::ERROR)
                    }
                }
            };
        }
        self.validate_match_exhaustiveness(sp, scr_ty, has_wildcard, covered_bool, &covered_variants);
        res_ty.unwrap_or(TypeId::UNIT)
    }

    #[allow(clippy::too_many_arguments)]
    fn check_match_arm(
        &mut self,
        eid: ExprId,
        arm_idx: usize,
        arm: &MatchArm,
        scr_ty: TypeId,
        has_wildcard: &mut bool,
        covered_bool: &mut [bool; 2],
        covered_variants: &mut [bool],
        expected_res: Option<TypeId>,
    ) -> TypeId {
        self.push_scope();
        match &arm.pat {
            Pattern::Wildcard(_) => { *has_wildcard = true; }
            Pattern::Bool(b, psp) => {
                if !self.unify(TypeId::BOOL, scr_ty) { self.type_mismatch(*psp, scr_ty, TypeId::BOOL); }
                else { covered_bool[*b as usize] = true; }
            }
            Pattern::Int(_, psp) => {
                if !self.unify(TypeId::I64, scr_ty) { self.type_mismatch(*psp, scr_ty, TypeId::I64); }
            }
            Pattern::Variant { enum_name, variant, binding, span: psp } => {
                self.check_variant_arm_pattern(eid, arm_idx, scr_ty, *enum_name, *variant, *binding, *psp, covered_variants);
            }
        }
        let arm_ty = self.check_expr(arm.body, expected_res);
        self.pop_scope();
        arm_ty
    }

    #[allow(clippy::too_many_arguments)]
    fn check_variant_arm_pattern(
        &mut self,
        eid: ExprId,
        arm_idx: usize,
        scr_ty: TypeId,
        enum_name: Sym,
        variant: Sym,
        binding: Option<Sym>,
        psp: Span,
        covered_variants: &mut [bool],
    ) {
        if self.check_container_variant_arm(eid, arm_idx, scr_ty, enum_name, variant, binding, psp, covered_variants) {
            return;
        }
        let Ty::Enum(en_id) = *self.env.ty(scr_ty) else {
            if scr_ty != TypeId::ERROR {
                self.diags.push(Diagnostic::error("E0308", psp, format!("expected `{}` pattern, found enum pattern", self.env.format_ty(scr_ty, self.interner))));
            }
            return;
        };
        let einfo = &self.env.enums[en_id.0 as usize];
        let einfo_s = self.interner.resolve(einfo.name);
        let pat_s = self.interner.resolve(enum_name);
        if einfo.name != enum_name && !einfo_s.starts_with(&format!("{pat_s}__")) {
            self.diags.push(Diagnostic::error("E0308", psp, format!("mismatched pattern enum: expected `{einfo_s}`, found `{pat_s}`")));
            return;
        }
        let Some(vinfo) = einfo.variants.iter().find(|v| v.name == variant) else {
            self.diags.push(Diagnostic::error("E0599", psp, format!("enum `{}` has no variant `{}`", self.interner.resolve(enum_name), self.interner.resolve(variant))));
            return;
        };
        covered_variants[vinfo.tag as usize] = true;
        self.bind_variant_arm_payload(eid, arm_idx, enum_name, variant, vinfo.payload, binding, psp);
    }

    pub(super) fn bind_variant_arm_payload(
        &mut self,
        eid: ExprId,
        arm_idx: usize,
        enum_name: Sym,
        variant: Sym,
        payload: Option<TypeId>,
        binding: Option<Sym>,
        psp: Span,
    ) {
        match (payload, binding) {
            (Some(pty), Some(bname)) => {
                let lid = self.alloc_local(bname, pty, false, psp);
                self.bind(bname, lid);
                self.out.arm_bindings.push((eid, arm_idx as u32, lid));
            }
            (Some(_), None) => {
                self.diags.push(Diagnostic::error("E0532", psp, format!("variant `{}::{}` carries a payload; bind it as `{}::{}(val)`",
                    self.interner.resolve(enum_name), self.interner.resolve(variant), self.interner.resolve(enum_name), self.interner.resolve(variant))));
            }
            (None, Some(_)) => {
                self.diags.push(Diagnostic::error("E0532", psp, format!("variant `{}::{}` has no payload to bind", self.interner.resolve(enum_name), self.interner.resolve(variant))));
            }
            (None, None) => {}
        }
    }

    fn validate_match_exhaustiveness(&mut self, sp: Span, scr_ty: TypeId, has_wildcard: bool, covered_bool: [bool; 2], covered_variants: &[bool]) {
        if has_wildcard || scr_ty == TypeId::ERROR { return; }
        if self.validate_container_exhaustiveness(sp, scr_ty, covered_variants) {
            return;
        }
        match *self.env.ty(scr_ty) {
            Ty::Enum(en_id) => {
                let einfo = &self.env.enums[en_id.0 as usize];
                let missing: Vec<String> = einfo.variants.iter().filter(|v| !covered_variants[v.tag as usize])
                    .map(|v| format!("{}::{}", self.interner.resolve(einfo.name), self.interner.resolve(v.name))).collect();
                if !missing.is_empty() {
                    self.diags.push(Diagnostic::error("E0004", sp, format!("non-exhaustive `match`: `{}` not covered", missing.join("`, `")))
                        .with_help("ensure all enum variants are handled or add a `_ => ...` wildcard arm"));
                }
            }
            Ty::Bool => {
                if !covered_bool[0] || !covered_bool[1] {
                    self.diags.push(Diagnostic::error("E0004", sp, "non-exhaustive `match` on `bool`: cover both `true` and `false` or `_`"));
                }
            }
            Ty::I64 | Ty::Str => {
                self.diags.push(Diagnostic::error("E0004", sp, "non-exhaustive `match`: `_ => ...` wildcard arm required"));
            }
            _ => {}
        }
    }
}
