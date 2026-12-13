// Copyright (c) Tadeop. All rights reserved.
// Lowers Rust macros (`println!`, `format!`, `eprintln!`, `assert_eq!`, `assert!`, `vec!`).

use syn::punctuated::Punctuated;
use syn::Token;

use super::context::{FnScope, LowerCtx};
use super::exprs::{infer_expr_ty, lower_expr};

pub fn lower_macro_expr(
    em: &syn::ExprMacro,
    expected_ty: Option<&str>,
    ctx: &mut LowerCtx,
    scope: &mut FnScope,
) -> String {
    let mname = em.mac.path.segments.last().map(|s| s.ident.to_string()).unwrap_or_default();
    let args = parse_macro_exprs(&em.mac);
    match mname.as_str() {
        "println" | "print" => {
            let fn_nm = if mname == "println" { "println" } else { "print" };
            if args.is_empty() { return format!("{}(\"\")", fn_nm); }
            if args.len() == 1 { return format!("{}({})", fn_nm, lower_expr(&args[0], None, ctx, scope)); }
            format!("{}({})", fn_nm, render_format_concat(&args, ctx, scope))
        }
        "eprintln" => {
            if args.is_empty() { "cli::eprintln(\"\")".into() }
            else { format!("cli::eprintln({})", render_format_concat(&args, ctx, scope)) }
        }
        "format" => render_format_concat(&args, ctx, scope),
        "assert_eq" if args.len() >= 2 => {
            format!("assert_eq({}, {})", strip_ref_arg(&args[0], ctx, scope), strip_ref_arg(&args[1], ctx, scope))
        }
        "assert_ne" if args.len() >= 2 => {
            format!("assert_eq(({}) != ({}), true)", strip_ref_arg(&args[0], ctx, scope), strip_ref_arg(&args[1], ctx, scope))
        }
        "assert" if !args.is_empty() => {
            let cond = lower_expr(&args[0], Some("bool"), ctx, scope);
            if matches!(cond.as_str(), "true" | "false") {
                format!("{{ let __cond = {}; assert_eq(__cond, true); }}", cond)
            } else {
                format!("assert_eq({}, true)", cond)
            }
        }
        "panic" | "unreachable" => "{ let __trap = false; assert_eq(__trap, true); }".into(),
        "vec" => lower_vec_macro(&args, expected_ty, ctx, scope),
        _ => "0".into(),
    }
}

fn parse_macro_exprs(mac: &syn::Macro) -> Vec<syn::Expr> {
    mac.parse_body_with(Punctuated::<syn::Expr, Token![,]>::parse_terminated)
        .map(|p| p.into_iter().collect())
        .unwrap_or_default()
}

fn strip_ref_arg(e: &syn::Expr, ctx: &mut LowerCtx, scope: &mut FnScope) -> String {
    if let syn::Expr::Reference(r) = e { lower_expr(&r.expr, None, ctx, scope) }
    else { lower_expr(e, None, ctx, scope) }
}

fn render_format_concat(args: &[syn::Expr], ctx: &mut LowerCtx, scope: &mut FnScope) -> String {
    let Some(syn::Expr::Lit(syn::ExprLit { lit: syn::Lit::Str(fmt_str), .. })) = args.first() else {
        return args.first().map(|a| stringify_arg(a, ctx, scope)).unwrap_or_else(|| "\"\"".into());
    };
    let normalized = fmt_str.value().replace("{:?}", "{}").replace("{:#?}", "{}");
    let parts: Vec<&str> = normalized.split("{}").collect();
    let mut pieces = Vec::new();
    for (idx, seg) in parts.iter().enumerate() {
        if !seg.is_empty() { pieces.push(format!("{:?}", seg)); }
        if idx < args.len().saturating_sub(1) {
            pieces.push(stringify_arg(&args[idx + 1], ctx, scope));
        }
    }
    if pieces.is_empty() { "\"\"".into() } else { pieces.join(" + ") }
}

fn stringify_arg(arg: &syn::Expr, ctx: &mut LowerCtx, scope: &mut FnScope) -> String {
    let ty = infer_expr_ty(arg, ctx, scope);
    let val = strip_ref_arg(arg, ctx, scope);
    if ty.as_deref() == Some("str") { val } else { format!("to_str({})", val) }
}

fn lower_vec_macro(
    args: &[syn::Expr], expected_ty: Option<&str>, ctx: &mut LowerCtx, scope: &mut FnScope,
) -> String {
    let tmp = scope.fresh_tmp("vec");
    let vty = expected_ty
        .filter(|t| t.starts_with("Vec<"))
        .map(str::to_string)
        .or_else(|| args.first().and_then(|a| infer_expr_ty(a, ctx, scope)).map(|e| format!("Vec<{}>", e)))
        .unwrap_or_else(|| "Vec<i64>".into());
    scope.locals.insert(tmp.clone(), vty.clone());
    scope.pre_stmts.push(format!("let mut {}: {} = Vec::new();", tmp, vty));
    for a in args {
        let v = lower_expr(a, None, ctx, scope);
        scope.pre_stmts.push(format!("{}.push({});", tmp, v));
    }
    tmp
}
