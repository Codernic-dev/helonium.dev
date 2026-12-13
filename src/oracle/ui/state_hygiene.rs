// SPDX-License-Identifier: Apache-2.0

use std::collections::HashMap;

use crate::ast::{Expr, ExprId, Pattern, TypeRef};
use crate::coc::CAP_UI;
use crate::loader::LoadedProject;
use crate::rt::ops_caps::is_op_allowed_by_mask;
use crate::sema::{CallKind, CheckedProgram, Ty};
use crate::span::{Diagnostic, FileRole};

pub fn check_o704_pure_views(
    project: &LoadedProject,
    checked: &CheckedProgram,
    diags: &mut Vec<Diagnostic>,
) {
    for comp in &project.ui.meta.components {
        let cf = &checked.funcs[comp.fn_idx];
        let cname = project.interner.resolve(comp.name);
        for meta in &cf.expr_meta {
            let is_bad = match meta.call {
                Some(CallKind::Rt { op, .. }) => !is_op_allowed_by_mask(op as u32, CAP_UI),
                Some(CallKind::ExternC { .. }) => true,
                _ => false,
            };
            if is_bad {
                diags.push(
                    Diagnostic::error(
                        "O704",
                        comp.span,
                        format!("Oracle Pure-View Violation: side-effecting I/O call forbidden inside `#[component]` `{cname}`"),
                    )
                    .with_help("confine network, disk, DB, AI, and system effects to `#[effect_port]` contracts"),
                );
                break;
            }
        }
    }
}

pub fn check_o705_exhaustive_states(
    project: &LoadedProject,
    checked: &CheckedProgram,
    diags: &mut Vec<Diagnostic>,
) {
    for comp in &project.ui.meta.components {
        let fdecl = &project.ast.funcs[comp.fn_idx];
        let cf = &checked.funcs[comp.fn_idx];
        let (st, en) = fdecl.expr_range;
        for ei in st..en {
            let Expr::Match { scrutinee, arms } = project.ast.expr(ExprId(ei)) else {
                continue;
            };
            let scrut_ty = cf.meta(*scrutinee).ty;
            let Ty::Enum(eid) = *checked.env.ty(scrut_ty) else {
                continue;
            };
            let ename_sym = checked.env.enums[eid.0 as usize].name;
            let ename = project.interner.resolve(ename_sym);
            let is_ui_sm = ename == "AsyncState"
                || ename.starts_with("AsyncState__")
                || project.ui.meta.is_state_machine_name(ename_sym);
            if !is_ui_sm {
                continue;
            }
            for arm in arms {
                if let Pattern::Wildcard(sp) = arm.pat {
                    diags.push(
                        Diagnostic::error(
                            "O705",
                            sp,
                            format!("Oracle Exhaustive-State Violation: wildcard `_` swallows variants of UI state `{ename}`"),
                        )
                        .with_help("explicitly match every variant (`Idle`, `Loading`, `Empty`, `Ready`, `Failed`)"),
                    );
                }
            }
        }
    }
}

pub fn check_o707_protocol_c02_hygiene(project: &LoadedProject, diags: &mut Vec<Diagnostic>) {
    let mut export_counts: HashMap<u32, usize> = HashMap::new();
    for comp in &project.ui.meta.components {
        let fdecl = &project.ast.funcs[comp.fn_idx];
        let role = project.source_map.files.get(comp.mod_id.0 as usize).map(|f| f.role).unwrap_or(FileRole::Prod);
        if role.is_ui() && fdecl.is_pub {
            let cnt = export_counts.entry(comp.mod_id.0).or_insert(0);
            *cnt += 1;
            if *cnt > 1 {
                push_o707_multi_export(comp.span, project.interner.resolve(comp.name), diags);
            }
        }
        check_component_signature(project, fdecl, diags);
    }
    for sm in &project.ui.meta.state_machines {
        let role = project.source_map.files.get(sm.mod_id.0 as usize).map(|f| f.role).unwrap_or(FileRole::Prod);
        if role.is_ui() {
            let cnt = export_counts.entry(sm.mod_id.0).or_insert(0);
            *cnt += 1;
            if *cnt > 1 {
                push_o707_multi_export(sm.span, project.interner.resolve(sm.name), diags);
            }
        }
    }
}

fn push_o707_multi_export(sp: crate::span::Span, name: &str, diags: &mut Vec<Diagnostic>) {
    diags.push(
        Diagnostic::error(
            "O707",
            sp,
            format!("Oracle Protocol C-02 Violation: UI module exports multiple public components/state-machines (`{name}`)"),
        )
        .with_help("Protocol C-02 mandates at most one public component or state machine per UI module file"),
    );
}

fn check_component_signature(
    project: &LoadedProject,
    fdecl: &crate::ast::FnDecl,
    diags: &mut Vec<Diagnostic>,
) {
    let fname = project.interner.resolve(fdecl.name);
    if fdecl.ret_ty.is_none() {
        diags.push(
            Diagnostic::error("O707", fdecl.name_span, format!("Oracle Protocol C-02 Violation: `#[component] fn {fname}` must declare an explicit `-> VNode` return type"))
                .with_help("add `-> VNode` to the component signature"),
        );
    }
    if fdecl.params.len() > 1 {
        diags.push(
            Diagnostic::error("O707", fdecl.name_span, format!("Oracle Protocol C-02 Violation: `#[component] fn {fname}` takes {} params (max 1 explicit `*Props` struct)", fdecl.params.len()))
                .with_help("bundle component inputs into a dedicated `struct <Name>Props`"),
        );
    } else if let Some(p) = fdecl.params.first() {
        if !type_ref_ends_with_props(project, p.ty) {
            diags.push(
                Diagnostic::error("O707", p.span, format!("Oracle Protocol C-02 Violation: component parameter `{}` must use an explicit `*Props` struct", project.interner.resolve(p.name)))
                    .with_help("declare `pub struct <Component>Props { ... }`"),
            );
        }
    }
}

fn type_ref_ends_with_props(project: &LoadedProject, tid: crate::ast::TypeRefId) -> bool {
    match project.ast.ty(tid) {
        TypeRef::Named(sym) => project.interner.resolve(*sym).ends_with("Props"),
        TypeRef::Ref { inner, .. } => type_ref_ends_with_props(project, *inner),
        _ => false,
    }
}
