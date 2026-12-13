// Copyright (c) Tadeop. All rights reserved.
// Lowers Rust `if`, `if let`, and `match` (including string & guard arms) into Helonium.

use super::context::{FnScope, LowerCtx};
use super::exprs::{infer_expr_ty, lower_expr};
pub use super::patterns::lower_pat_str;
use super::patterns::extract_payload_bindings;
use super::stmts::lower_block_lines;

pub fn lower_if_expr(
    if_expr: &syn::ExprIf,
    expected_ty: Option<&str>,
    ctx: &mut LowerCtx,
    scope: &mut FnScope,
) -> String {
    if let syn::Expr::Let(el) = &*if_expr.cond {
        return lower_if_let(el, &if_expr.then_branch, if_expr.else_branch.as_ref().map(|(_, e)| &**e), expected_ty, ctx, scope);
    }
    let cond = lower_expr(&if_expr.cond, Some("bool"), ctx, scope);
    let then_body = format_inline_block(&lower_block_lines(&if_expr.then_branch, ctx, scope));
    if let Some((_, else_e)) = &if_expr.else_branch {
        match &**else_e {
            syn::Expr::If(nested_if) => format!("if {} {} else {}", cond, then_body, lower_if_expr(nested_if, expected_ty, ctx, scope)),
            syn::Expr::Block(eb) => format!("if {} {} else {}", cond, then_body, format_inline_block(&lower_block_lines(&eb.block, ctx, scope))),
            other => format!("if {} {} else {{ {} }}", cond, then_body, lower_expr(other, expected_ty, ctx, scope)),
        }
    } else {
        format!("if {} {}", cond, then_body)
    }
}

fn lower_if_let(
    el: &syn::ExprLet, then_blk: &syn::Block, else_expr: Option<&syn::Expr>,
    expected_ty: Option<&str>, ctx: &mut LowerCtx, scope: &mut FnScope,
) -> String {
    let scrut = lower_expr(&el.expr, None, ctx, scope);
    let sty = infer_expr_ty(&el.expr, ctx, scope);
    let (pstr, bind_opt) = lower_pat_str(&el.pat, sty.as_deref(), ctx);
    let mut then_scope = scope.clone();
    if let Some((bname, bty)) = bind_opt { then_scope.locals.insert(bname, bty); }
    let mut then_lines = extract_payload_bindings(&el.pat, sty.as_deref(), ctx, &mut then_scope);
    then_lines.extend(lower_block_lines(then_blk, ctx, &mut then_scope));
    scope.temp_counter = then_scope.temp_counter;

    let else_str = match else_expr {
        Some(syn::Expr::Block(eb)) => format_inline_block(&lower_block_lines(&eb.block, ctx, scope)),
        Some(other) => format!("{{ {} }}", lower_expr(other, expected_ty, ctx, scope)),
        None => "{ () }".to_string(),
    };
    format!("match {} {{\n    {} => {},\n    _ => {},\n}}", scrut, pstr, format_inline_block(&then_lines), else_str)
}

pub fn lower_match_expr(
    m: &syn::ExprMatch, expected_ty: Option<&str>, ctx: &mut LowerCtx, scope: &mut FnScope,
) -> String {
    let scrut = lower_expr(&m.expr, None, ctx, scope);
    let sty = infer_expr_ty(&m.expr, ctx, scope);
    if sty.as_deref() == Some("str") || m.arms.iter().any(|a| is_str_lit_pat(&a.pat) || a.guard.is_some()) {
        return lower_match_as_if_chain(&scrut, &m.arms, expected_ty, ctx, scope);
    }
    let mut arm_lines = Vec::new();
    for arm in &m.arms {
        for single_pat in flatten_or_pats(&arm.pat) {
            let (pstr, bind_opt) = lower_pat_str(single_pat, sty.as_deref(), ctx);
            let mut arm_scope = scope.clone();
            if let Some((bname, bty)) = bind_opt { arm_scope.locals.insert(bname, bty); }
            let mut prefix = extract_payload_bindings(single_pat, sty.as_deref(), ctx, &mut arm_scope);
            let body_s = lower_arm_body(&arm.body, expected_ty, ctx, &mut arm_scope, &mut prefix);
            scope.temp_counter = arm_scope.temp_counter;
            arm_lines.push(format!("    {} => {},", pstr, body_s));
        }
    }
    format!("match {} {{\n{}\n}}", scrut, arm_lines.join("\n"))
}

fn lower_arm_body(
    body: &syn::Expr, expected_ty: Option<&str>, ctx: &mut LowerCtx,
    scope: &mut FnScope, prefix: &mut Vec<String>,
) -> String {
    if let syn::Expr::Block(eb) = body {
        prefix.extend(lower_block_lines(&eb.block, ctx, scope));
        format_inline_block(prefix)
    } else {
        let e = lower_expr(body, expected_ty, ctx, scope);
        prefix.append(&mut scope.pre_stmts);
        if prefix.is_empty() { e } else { prefix.push(e); format_inline_block(prefix) }
    }
}

fn lower_match_as_if_chain(
    scrut: &str, arms: &[syn::Arm], expected_ty: Option<&str>, ctx: &mut LowerCtx, scope: &mut FnScope,
) -> String {
    let tmp = scope.fresh_tmp("scrut");
    scope.pre_stmts.push(format!("let {} = {};", tmp, scrut));
    let mut out = String::new();
    for (idx, arm) in arms.iter().enumerate() {
        let mut arm_scope = scope.clone();
        let mut prefix = Vec::new();
        let body_s = lower_arm_body(&arm.body, expected_ty, ctx, &mut arm_scope, &mut prefix);
        scope.temp_counter = arm_scope.temp_counter;
        let blk = if body_s.starts_with('{') { body_s } else { format!("{{ {} }}", body_s) };
        let cond = pat_to_bool_cond(&tmp, &arm.pat, arm.guard.as_ref().map(|(_, g)| &**g), ctx, scope);
        if cond == "true" || idx + 1 == arms.len() {
            if out.is_empty() { return blk; }
            out.push_str(&format!(" else {}", blk));
            break;
        } else if out.is_empty() {
            out.push_str(&format!("if {} {}", cond, blk));
        } else {
            out.push_str(&format!(" else if {} {}", cond, blk));
        }
    }
    out
}

fn pat_to_bool_cond(
    tmp: &str, pat: &syn::Pat, guard: Option<&syn::Expr>, ctx: &mut LowerCtx, scope: &mut FnScope,
) -> String {
    let base = match pat {
        syn::Pat::Wild(_) | syn::Pat::Ident(_) => "true".into(),
        syn::Pat::Lit(pl) => format!("{} == {}", tmp, lower_expr(&syn::Expr::Lit(pl.clone()), None, ctx, scope)),
        syn::Pat::Or(or_p) => or_p.cases.iter()
            .map(|c| pat_to_bool_cond(tmp, c, None, ctx, scope))
            .collect::<Vec<_>>().join(" || "),
        _ => "true".into(),
    };
    if let Some(g) = guard {
        let gs = lower_expr(g, Some("bool"), ctx, scope);
        if base == "true" { gs } else { format!("({}) && ({})", base, gs) }
    } else {
        base
    }
}

fn flatten_or_pats(pat: &syn::Pat) -> Vec<&syn::Pat> {
    if let syn::Pat::Or(or_p) = pat { or_p.cases.iter().collect() } else { vec![pat] }
}

fn is_str_lit_pat(pat: &syn::Pat) -> bool {
    matches!(pat, syn::Pat::Lit(pl) if matches!(pl.lit, syn::Lit::Str(_)))
}

pub fn format_inline_block(lines: &[String]) -> String {
    if lines.is_empty() { return "{ () }".into(); }
    format!("{{\n        {}\n    }}", lines.join("\n        "))
}
