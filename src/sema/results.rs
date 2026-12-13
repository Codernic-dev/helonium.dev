// SPDX-License-Identifier: Apache-2.0

use std::collections::HashMap;

use crate::ast::ExprId;

use super::env::GlobalEnv;
use super::scope_types::{ExprMeta, LocalInfo};
use super::types::{FuncId, LocalId};

#[derive(Clone)]
pub struct CheckedFn {
    pub func_id: FuncId, pub expr_base: u32,
    pub expr_meta: Vec<ExprMeta>,
    pub extra_meta: HashMap<ExprId, ExprMeta>,
    pub locals: Vec<LocalInfo>,
    pub arm_bindings: Vec<(ExprId, u32, LocalId)>,
    pub result_local: Option<LocalId>, pub uses_rt: bool,
    pub elide_requires: bool, pub elide_ensures: bool,
}

impl CheckedFn {
    #[inline]
    pub fn meta(&self, id: ExprId) -> &ExprMeta {
        let idx = id.0.wrapping_sub(self.expr_base) as usize;
        if idx < self.expr_meta.len() {
            &self.expr_meta[idx]
        } else {
            &self.extra_meta[&id]
        }
    }

    #[inline]
    pub fn meta_mut(&mut self, id: ExprId) -> &mut ExprMeta {
        let idx = id.0.wrapping_sub(self.expr_base) as usize;
        if idx < self.expr_meta.len() {
            &mut self.expr_meta[idx]
        } else {
            self.extra_meta.entry(id).or_default()
        }
    }

    pub fn arm_binding(&self, match_expr: ExprId, arm_idx: usize) -> Option<LocalId> {
        self.arm_bindings
            .iter()
            .find(|&&(e, idx, _)| e == match_expr && idx == arm_idx as u32)
            .map(|&(_, _, l)| l)
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct ProofStats {
    pub proven_contracts: usize,
    pub elided_bounds_checks: usize,
    pub proven_preconditions: usize,
    pub elided_contract_checks: usize,
}

pub struct CheckedProgram {
    pub env: GlobalEnv,
    pub funcs: Vec<CheckedFn>,
    pub fn_closures: Vec<super::closure_types::ClosureTable>,
    pub uses_rt: bool,
    pub proof_stats: ProofStats,
}
