// SPDX-License-Identifier: Apache-2.0

use crate::ast::{Ast, FnDecl};
use crate::intern::Interner;
use crate::sema::{CheckedFn, ClosureTable, GlobalEnv};
use crate::span::Diagnostic;

use super::liveness::LivenessPass;
use super::state::{BorrowChecker, BorrowContext, LivenessData, MoveState};

pub fn check_fn(
    fdecl: &FnDecl,
    ast: &Ast,
    env: &GlobalEnv,
    interner: &Interner,
    checked: &CheckedFn,
    closures: &ClosureTable,
    diags: &mut Vec<Diagnostic>,
) {
    let live = run_liveness(fdecl, ast, checked);
    let local_len = checked.locals.len();
    let ctx = BorrowContext {
        ast,
        env,
        interner,
        checked,
        closures,
    };
    let mut bc = BorrowChecker {
        ctx,
        live,
        states: vec![MoveState::Valid; local_len],
        loans: Vec::new(),
        ref_origins: vec![None; local_len],
        loop_saved: Vec::new(),
        diags,
    };
    run_checker(&mut bc, fdecl);
}

fn run_liveness(fdecl: &FnDecl, ast: &Ast, checked: &CheckedFn) -> LivenessData {
    let mut live = LivenessPass::new(ast, checked);
    if let Some(req_e) = fdecl.requires {
        live.visit_expr(req_e);
    }
    live.visit_block(&fdecl.body);
    if let Some(ens_e) = fdecl.ensures {
        live.visit_expr(ens_e);
    }
    live.finish()
}

fn run_checker(bc: &mut BorrowChecker, fdecl: &FnDecl) {
    if let Some(req_e) = fdecl.requires {
        let rs = bc.step_of(req_e);
        bc.check_value_expr(req_e, rs);
    }
    bc.check_block(&fdecl.body);
    if let Some(tail) = fdecl.body.tail {
        bc.check_return_escape(tail, bc.ctx.ast.expr_span(tail));
    }
    if let Some(ens_e) = fdecl.ensures {
        let es = bc.step_of(ens_e);
        bc.expire_loans(es);
        bc.check_value_expr(ens_e, es);
    }
}
