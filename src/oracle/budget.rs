// SPDX-License-Identifier: Apache-2.0

use crate::ast::{Ast, BudgetSpec, ModId, Span};
use crate::loader::LoadedProject;
use crate::rt::RtOp;
use crate::sema::{CallKind, CheckedFn, CheckedProgram};
use crate::span::Diagnostic;

fn find_fn_budget(ast: &Ast, mod_id: ModId, fn_span: Span) -> Option<&BudgetSpec> {
    ast.budgets.iter().filter(|b| b.mod_id == mod_id && b.span.end <= fn_span.start + 96)
        .min_by_key(|b| fn_span.start.saturating_sub(b.span.end))
}

fn inspect_fn_agentic_calls(cf: &CheckedFn, self_idx: usize) -> (bool, bool, bool) {
    let (mut has_spawn, mut has_ai, mut has_self_rec) = (false, false, false);
    for meta in &cf.expr_meta {
        match meta.call {
            Some(CallKind::SpawnTask { .. }) | Some(CallKind::SpawnClosure) => has_spawn = true,
            Some(CallKind::User(fid)) if fid.0 as usize == self_idx => has_self_rec = true,
            Some(CallKind::Rt { op: RtOp::AiAsk | RtOp::AiAskSystem | RtOp::AiAskJson, .. }) => has_ai = true,
            _ => {}
        }
    }
    (has_spawn, has_ai, has_self_rec)
}

pub(super) fn check_budget_oracles(
    project: &LoadedProject,
    checked: &CheckedProgram,
    diags: &mut Vec<Diagnostic>,
) {
    for b in &project.ast.budgets {
        if (b.tokens == 0 && b.fuel == 0) || b.max_depth == 0 {
            diags.push(Diagnostic::error(
                "O602",
                b.span,
                "`#[budget]` limits must specify max_depth > 0 and tokens > 0 or fuel > 0",
            ));
        }
    }
    for (fi, fdecl) in project.ast.funcs.iter().enumerate() {
        let Some(cf) = checked.funcs.get(fi) else { continue; };
        let (has_spawn, has_ai, has_rec) = inspect_fn_agentic_calls(cf, fi);
        if has_rec && (has_spawn || has_ai) && find_fn_budget(&project.ast, fdecl.mod_id, fdecl.span).is_none() {
            let fname = project.interner.resolve(fdecl.name);
            diags.push(Diagnostic::error(
                "O601",
                fdecl.name_span,
                format!("recursive agentic/spawn function `{fname}` requires `#[budget(tokens = ..., fuel = ..., max_depth = ...)]`"),
            ));
        }
    }
}
