// SPDX-License-Identifier: Apache-2.0

use crate::ast::{Expr, FnDecl};
use crate::loader::LoadedProject;
use crate::sema::{CallKind, CheckedFn, CheckedProgram, FuncId};
use crate::span::Diagnostic;

fn is_forbidden_kernel_op(op: u32) -> bool {
    matches!(op, 1..=99 | 100..=139 | 140..=189 | 190..=198 | 200..=229 | 260..=269 | 420..=434)
}

pub fn check_o601_kernel_purity(
    project: &LoadedProject,
    checked: &CheckedProgram,
    diags: &mut Vec<Diagnostic>,
) {
    for (fi, fdecl) in project.ast.funcs.iter().enumerate() {
        if !fdecl.is_kernel {
            continue;
        }
        let cf = &checked.funcs[fi];
        check_kernel_calls(fdecl, fi, cf, diags);
        check_kernel_ast_nodes(project, fdecl, diags);
    }
}

fn check_kernel_calls(
    fdecl: &FnDecl,
    current_fid: usize,
    cf: &CheckedFn,
    diags: &mut Vec<Diagnostic>,
) {
    for meta in &cf.expr_meta {
        if let Some(ref call) = meta.call {
            check_rt_and_extern(fdecl, call, diags);
            check_recursion_and_spawn(fdecl, current_fid, call, diags);
        }
    }
}

fn check_rt_and_extern(fdecl: &FnDecl, call: &CallKind, diags: &mut Vec<Diagnostic>) {
    match call {
        CallKind::Rt { op, .. } if is_forbidden_kernel_op(*op as u32) => {
            diags.push(Diagnostic::error(
                "O601",
                fdecl.name_span,
                format!("Oracle GPU Kernel Purity Violation: host runtime I/O operation (op {}) forbidden in #[kernel]", *op as u32),
            ).with_help("GPU kernels must execute pure arithmetic/tensor compute without I/O"));
        }
        CallKind::ExternC { .. } => {
            diags.push(Diagnostic::error(
                "O601",
                fdecl.name_span,
                "Oracle GPU Kernel Purity Violation: extern \"C\" calls are forbidden in #[kernel]",
            ).with_help("use pure arithmetic operations or GPU builtins in kernels"));
        }
        _ => {}
    }
}

fn check_recursion_and_spawn(
    fdecl: &FnDecl,
    current_fid: usize,
    call: &CallKind,
    diags: &mut Vec<Diagnostic>,
) {
    let cur_id = FuncId(current_fid as u32);
    let is_rec = match call {
        CallKind::User(fid) => *fid == cur_id,
        CallKind::UserMethod { func, .. } => *func == cur_id,
        _ => false,
    };
    if is_rec {
        diags.push(Diagnostic::error(
            "O601",
            fdecl.name_span,
            "Oracle GPU Kernel Purity Violation: direct recursion is forbidden in #[kernel]",
        ).with_help("GPU compute kernels do not support recursive call stacks; use loops"));
    }
    if let CallKind::SpawnTask { .. } = call {
        diags.push(Diagnostic::error(
            "O601",
            fdecl.name_span,
            "Oracle GPU Kernel Purity Violation: concurrency spawn is forbidden in #[kernel]",
        ).with_help("GPU compute parallelism is managed via threadgrid/workgroups"));
    }
}

fn check_kernel_ast_nodes(
    project: &LoadedProject,
    fdecl: &FnDecl,
    diags: &mut Vec<Diagnostic>,
) {
    let (st, en) = fdecl.expr_range;
    for eid_idx in st..en {
        let eid = crate::ast::ExprId(eid_idx);
        let sp = project.ast.expr_span(eid);
        if let Expr::Str(_) = project.ast.expr(eid) {
            diags.push(Diagnostic::error(
                "O601",
                sp,
                "Oracle GPU Kernel Purity Violation: string literal allocation is forbidden in #[kernel]",
            ).with_help("GPU kernels operate exclusively on numeric and buffer data"));
        }
    }
}
