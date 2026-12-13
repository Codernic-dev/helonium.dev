// SPDX-License-Identifier: Apache-2.0

use std::collections::HashMap;

use crate::ast::{Ast, ExprId};
use crate::intern::Interner;
use crate::sema::{CheckedFn, ClosureTable, GlobalEnv, LocalId, Ty, TypeId};
use crate::span::{Diagnostic, Span};

#[derive(Copy, Clone, Debug)]
pub(super) enum MoveState {
    Valid,
    Moved(Span),
}

#[derive(Copy, Clone, Debug)]
pub(super) struct Loan {
    pub(super) target: LocalId,
    pub(super) mutable: bool,
    pub(super) span: Span,
    pub(super) expires_at: u32,
}

#[derive(Copy, Clone)]
pub(super) enum PlaceBase {
    DirectLocal(LocalId),
    ThroughRef {
        root_ref: LocalId,
        all_mut_refs: bool,
    },
    Other,
}

pub(super) struct BorrowContext<'a> {
    pub(super) ast: &'a Ast,
    pub(super) env: &'a GlobalEnv,
    pub(super) interner: &'a Interner,
    pub(super) checked: &'a CheckedFn,
    pub(super) closures: &'a ClosureTable,
}

#[derive(Default)]
pub(super) struct LivenessData {
    pub(super) expr_step: Vec<u32>,
    pub(super) extra_step: HashMap<ExprId, u32>,
    pub(super) last_use: Vec<u32>,
}

pub(super) struct BorrowChecker<'a> {
    pub(super) ctx: BorrowContext<'a>,
    pub(super) live: LivenessData,
    pub(super) states: Vec<MoveState>,
    pub(super) loans: Vec<Loan>,
    pub(super) ref_origins: Vec<Option<Span>>,
    pub(super) loop_saved: Vec<(u32, Vec<MoveState>)>,
    pub(super) diags: &'a mut Vec<Diagnostic>,
}

impl<'a> BorrowChecker<'a> {
    #[inline]
    pub(super) fn step_of(&self, eid: ExprId) -> u32 {
        let idx = eid.0.wrapping_sub(self.ctx.checked.expr_base) as usize;
        if idx < self.live.expr_step.len() {
            self.live.expr_step[idx]
        } else {
            self.live.extra_step.get(&eid).copied().unwrap_or(0)
        }
    }

    pub(super) fn expire_loans(&mut self, current_step: u32) {
        self.loans.retain(|l| current_step <= l.expires_at);
    }

    pub(super) fn local_name(&self, lid: LocalId) -> &str {
        self.ctx.interner.resolve(self.ctx.checked.locals[lid.0 as usize].name)
    }

    pub(super) fn ty_contains_ref(&self, ty: TypeId) -> bool {
        match *self.ctx.env.ty(ty) {
            Ty::Ref { .. }
            | Ty::DynPort { .. }
            | Ty::Slice { .. }
            | Ty::Fn { .. }
            | Ty::ClosureAny => true,
            Ty::Struct(sid) => self.ctx.env.structs[sid.0 as usize]
                .fields
                .iter()
                .any(|f| self.ty_contains_ref(f.ty)),
            Ty::Enum(eid) => self.ctx.env.enums[eid.0 as usize]
                .variants
                .iter()
                .any(|v| v.payload.is_some_and(|p| self.ty_contains_ref(p))),
            _ => false,
        }
    }
}
