// SPDX-License-Identifier: Apache-2.0

use crate::ast::{Expr, ExprId};
use crate::loader::LoadedProject;
use crate::span::{Diagnostic, FileRole, Span};

pub fn check_o703_magic_styling(project: &LoadedProject, diags: &mut Vec<Diagnostic>) {
    for fdecl in &project.ast.funcs {
        let role = project
            .source_map
            .files
            .get(fdecl.mod_id.0 as usize)
            .map(|f| f.role)
            .unwrap_or(FileRole::Prod);
        if !role.is_ui() {
            continue;
        }
        let (st, en) = fdecl.expr_range;
        for ei in st..en {
            let eid = ExprId(ei);
            let sp = project.ast.expr_span(eid);
            match project.ast.expr(eid) {
                Expr::Str(sym) => {
                    let s = project.interner.resolve(*sym);
                    if is_magic_style_literal(s) {
                        push_o703(sp, s, diags);
                    }
                }
                Expr::PathCall { ns, member, args, .. } => {
                    check_inline_style_attr(project, *ns, *member, args, sp, diags);
                }
                _ => {}
            }
        }
    }
}

fn check_inline_style_attr(
    project: &LoadedProject,
    ns: crate::intern::Sym,
    member: crate::intern::Sym,
    args: &[ExprId],
    sp: Span,
    diags: &mut Vec<Diagnostic>,
) {
    if project.interner.resolve(ns) == "ui"
        && project.interner.resolve(member) == "set_attr"
        && args.len() >= 2
    {
        if let Expr::Str(attr_sym) = project.ast.expr(args[1]) {
            if project.interner.resolve(*attr_sym).eq_ignore_ascii_case("style") {
                push_o703(sp, "style", diags);
            }
        }
    }
}

fn push_o703(sp: Span, val: &str, diags: &mut Vec<Diagnostic>) {
    diags.push(
        Diagnostic::error(
            "O703",
            sp,
            format!("Oracle Zero-Magic-Styling Violation: raw CSS value `{val}` forbidden in Helonium UI modules"),
        )
        .with_help("use closed Design System tokens (`ColorToken`, `SpaceToken`, `RadiusToken`, `StyleSpec`)"),
    );
}

fn is_magic_style_literal(raw: &str) -> bool {
    let s = raw.trim();
    if let Some(hex) = s.strip_prefix('#') {
        if matches!(hex.len(), 3 | 4 | 6 | 8) && hex.chars().all(|c| c.is_ascii_hexdigit()) {
            return true;
        }
    }
    let lower = s.to_ascii_lowercase();
    if lower.starts_with("rgb(")
        || lower.starts_with("rgba(")
        || lower.starts_with("hsl(")
        || lower.starts_with("hsla(")
    {
        return true;
    }
    has_css_dimension_unit(&lower)
}

fn has_css_dimension_unit(lower: &str) -> bool {
    for unit in &["px", "rem", "em", "vh", "vw"] {
        if let Some(num) = lower.strip_suffix(unit) {
            if !num.is_empty() && num.chars().all(|c| c.is_ascii_digit() || c == '.') {
                return true;
            }
        }
    }
    false
}

pub fn check_o706_a11y_contracts(project: &LoadedProject, diags: &mut Vec<Diagnostic>) {
    for comp in &project.ui.meta.components {
        let fdecl = &project.ast.funcs[comp.fn_idx];
        let (st, en) = fdecl.expr_range;
        for ei in st..en {
            let eid = ExprId(ei);
            let sp = project.ast.expr_span(eid);
            match project.ast.expr(eid) {
                Expr::Call { callee, args, .. } => {
                    let cname = project.interner.resolve(*callee);
                    check_a11y_builder_call(project, cname, args, sp, diags);
                }
                Expr::PathCall { member, args, .. } => {
                    let cname = project.interner.resolve(*member);
                    check_a11y_builder_call(project, cname, args, sp, diags);
                }
                _ => {}
            }
        }
    }
}

fn check_a11y_builder_call(
    project: &LoadedProject,
    callee: &str,
    args: &[ExprId],
    sp: Span,
    diags: &mut Vec<Diagnostic>,
) {
    let a11y_idx = match callee {
        "button" | "input" | "modal" | "image" | "brick" => 1usize,
        "link" | "button_action" | "input_bound" => 2usize,
        _ => return,
    };
    let Some(&a11y_eid) = args.get(a11y_idx) else {
        push_o706(sp, callee, diags);
        return;
    };
    if is_empty_a11y_expr(project, a11y_eid) {
        push_o706(sp, callee, diags);
    }
}

fn is_empty_a11y_expr(project: &LoadedProject, eid: ExprId) -> bool {
    match project.ast.expr(eid) {
        Expr::PathCall { ns, member, args, .. } => {
            if project.interner.resolve(*ns) != "A11yProps" {
                return false;
            }
            let m = project.interner.resolve(*member);
            if m == "none" {
                return true;
            }
            if matches!(m, "label" | "image" | "dialog") {
                return args.first().is_some_and(|&a| {
                    matches!(project.ast.expr(a), Expr::Str(s) if project.interner.resolve(*s).trim().is_empty())
                });
            }
            false
        }
        Expr::StructInit { fields, .. } => fields.iter().all(|(k, ve, _)| {
            let kn = project.interner.resolve(*k);
            if matches!(kn, "aria_label" | "alt") {
                matches!(project.ast.expr(*ve), Expr::Str(s) if project.interner.resolve(*s).trim().is_empty())
            } else {
                true
            }
        }),
        _ => false,
    }
}

fn push_o706(sp: Span, callee: &str, diags: &mut Vec<Diagnostic>) {
    diags.push(
        Diagnostic::error(
            "O706",
            sp,
            format!("Oracle Accessibility Violation: `{callee}` requires non-empty `A11yProps` (`aria_label` or `alt`)"),
        )
        .with_help("pass `A11yProps::label(\"...\")`, `A11yProps::image(\"...\")`, or `A11yProps::dialog(\"...\")`"),
    );
}
