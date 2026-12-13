// SPDX-License-Identifier: Apache-2.0

use crate::sema::{LocalId, Ty};
use crate::span::{Diagnostic, Span};

use super::state::BorrowChecker;

impl<'a> BorrowChecker<'a> {
    pub(super) fn validate_direct_borrow_mutability(
        &mut self,
        lid: LocalId,
        mutable: bool,
        sp: Span,
    ) -> bool {
        let linfo = &self.ctx.checked.locals[lid.0 as usize];
        let is_mut_ref_like = matches!(
            *self.ctx.env.ty(linfo.ty),
            Ty::DynPort { mutable: true, .. } | Ty::Slice { mutable: true, .. } | Ty::Ref { mutable: true, .. }
        );
        if mutable && !linfo.mutable && !is_mut_ref_like {
            let name = self.local_name(lid).to_string();
            let param_cnt = self.ctx.env.funcs[self.ctx.checked.func_id.0 as usize].params.len();
            let mut diag = Diagnostic::error(
                "E0596",
                sp,
                format!("cannot borrow `{name}` as mutable, as it is not declared as mutable"),
            )
            .with_secondary(linfo.span, "not mutable")
            .with_help(format!("consider changing this to be mutable: `let mut {name}`"));
            if (lid.0 as usize) >= param_cnt && linfo.span.end > linfo.span.start {
                diag = diag.with_suggested_fix(
                    format!("make `{name}` mutable"),
                    format!("mut {name}"),
                    linfo.span,
                );
            }
            self.diags.push(diag);
            false
        } else {
            true
        }
    }

    pub(super) fn validate_mutable_borrow_conflicts(
        &mut self,
        lid: LocalId,
        sp: Span,
    ) -> bool {
        let Some(existing) = self.loans.iter().find(|l| l.target == lid).copied() else {
            return false;
        };
        if existing.mutable {
            self.diags.push(
                Diagnostic::error(
                    "E0499",
                    sp,
                    format!(
                        "cannot borrow `{}` as mutable more than once at a time",
                        self.local_name(lid)
                    ),
                )
                .with_primary_label("second mutable borrow occurs here")
                .with_secondary(existing.span, "first mutable borrow occurs here"),
            );
        } else {
            self.diags.push(
                Diagnostic::error(
                    "E0502",
                    sp,
                    format!(
                        "cannot borrow `{}` as mutable because it is also borrowed as immutable",
                        self.local_name(lid)
                    ),
                )
                .with_primary_label("mutable borrow occurs here")
                .with_secondary(existing.span, "immutable borrow occurs here"),
            );
        }
        true
    }

    pub(super) fn validate_shared_borrow_conflicts(
        &mut self,
        lid: LocalId,
        sp: Span,
    ) -> bool {
        let Some(existing) = self
            .loans
            .iter()
            .find(|l| l.target == lid && l.mutable)
            .copied()
        else {
            return false;
        };
        self.diags.push(
            Diagnostic::error(
                "E0502",
                sp,
                format!(
                    "cannot borrow `{}` as immutable because it is also borrowed as mutable",
                    self.local_name(lid)
                ),
            )
            .with_primary_label("immutable borrow occurs here")
            .with_secondary(existing.span, "mutable borrow occurs here"),
        );
        true
    }
}
