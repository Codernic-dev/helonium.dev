// SPDX-License-Identifier: Apache-2.0

use crate::ast::ExprId;
use crate::intern::Sym;
use crate::span::{Diagnostic, Span};
use super::checker_core::FnChecker;
use super::types::{Ty, TypeId};

impl<'a> FnChecker<'a> {
    #[allow(clippy::too_many_arguments)]
    pub(super) fn check_container_variant_arm(
        &mut self,
        eid: ExprId,
        arm_idx: usize,
        scr_ty: TypeId,
        enum_name: Sym,
        variant: Sym,
        binding: Option<Sym>,
        psp: Span,
        covered_variants: &mut [bool],
    ) -> bool {
        let kw = &self.interner.kw;
        if let Ty::Option(inner) = *self.env.ty(scr_ty) {
            if enum_name != kw.ty_option {
                self.diags.push(Diagnostic::error("E0308", psp, format!("mismatched pattern: expected `Option`, found `{}`", self.interner.resolve(enum_name))));
                return true;
            }
            let (tag, payload) = if variant == kw.sym_none { (0, None) } else if variant == kw.sym_some { (1, Some(inner)) } else {
                self.diags.push(Diagnostic::error("E0599", psp, format!("`Option` has no variant `{}`", self.interner.resolve(variant))));
                return true;
            };
            covered_variants[tag] = true;
            self.bind_variant_arm_payload(eid, arm_idx, enum_name, variant, payload, binding, psp);
            return true;
        }
        if let Ty::Result { ok, err } = *self.env.ty(scr_ty) {
            if enum_name != kw.ty_result {
                self.diags.push(Diagnostic::error("E0308", psp, format!("mismatched pattern: expected `Result`, found `{}`", self.interner.resolve(enum_name))));
                return true;
            }
            let (tag, payload) = if variant == kw.sym_ok { (0, Some(ok)) } else if variant == kw.sym_err { (1, Some(err)) } else {
                self.diags.push(Diagnostic::error("E0599", psp, format!("`Result` has no variant `{}`", self.interner.resolve(variant))));
                return true;
            };
            covered_variants[tag] = true;
            self.bind_variant_arm_payload(eid, arm_idx, enum_name, variant, payload, binding, psp);
            return true;
        }
        false
    }

    pub(super) fn validate_container_exhaustiveness(&mut self, sp: Span, scr_ty: TypeId, covered_variants: &[bool]) -> bool {
        if let Ty::Option(_) = *self.env.ty(scr_ty) {
            let mut missing = Vec::new();
            if !covered_variants.first().copied().unwrap_or(false) { missing.push("Option::None"); }
            if !covered_variants.get(1).copied().unwrap_or(false) { missing.push("Option::Some"); }
            if !missing.is_empty() {
                self.diags.push(Diagnostic::error("E0004", sp, format!("non-exhaustive `match`: `{}` not covered", missing.join("`, `"))).with_help("cover both `Option::Some` and `Option::None` or add `_ => ...`"));
            }
            return true;
        }
        if let Ty::Result { .. } = *self.env.ty(scr_ty) {
            let mut missing = Vec::new();
            if !covered_variants.first().copied().unwrap_or(false) { missing.push("Result::Ok"); }
            if !covered_variants.get(1).copied().unwrap_or(false) { missing.push("Result::Err"); }
            if !missing.is_empty() {
                self.diags.push(Diagnostic::error("E0004", sp, format!("non-exhaustive `match`: `{}` not covered", missing.join("`, `"))).with_help("cover both `Result::Ok` and `Result::Err` or add `_ => ...`"));
            }
            return true;
        }
        false
    }
}
