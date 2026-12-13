// Copyright (c) Tadeop. All rights reserved.
// Expression type inference, `as` numeric casts, and `?` try-operator desugaring.

use std::collections::BTreeMap;
use super::context::{sanitize_type_ident, FnScope, LowerCtx};
use super::exprs::lower_expr;
use super::types::lower_type;

pub fn lower_cast_expr(ec: &syn::ExprCast, ctx: &mut LowerCtx, scope: &mut FnScope) -> String {
    let target = lower_type(&ec.ty, ctx, &BTreeMap::new()).helo;
    let src_ty = infer_expr_ty(&ec.expr, ctx, scope);
    let inner = lower_expr(&ec.expr, None, ctx, scope);
    if target == "f64" && src_ty.as_deref() != Some("f64") {
        format!("({}).to_f64()", inner)
    } else if target == "i64" && src_ty.as_deref() == Some("f64") {
        format!("({}).to_i64()", inner)
    } else {
        inner
    }
}

pub fn lower_try_expr(et: &syn::ExprTry, ctx: &mut LowerCtx, scope: &mut FnScope) -> String {
    let inner = lower_expr(&et.expr, None, ctx, scope);
    let expr_ty = infer_expr_ty(&et.expr, ctx, scope)
        .or_else(|| scope.ret_ty.clone())
        .unwrap_or_else(|| "ResultI64".into());
    let tmp = scope.fresh_tmp("try");
    let ok_val = scope.fresh_tmp("ok");
    scope.pre_stmts.push(format!("let {} = {};", tmp, inner));
    let ret_en = scope.ret_ty.clone().unwrap_or_else(|| expr_ty.clone());
    if expr_ty.starts_with("Option") {
        scope.pre_stmts.push(format!(
            "let {} = match {} {{ {}::Some(__v) => __v, {}::None => {{ return {}::None; }} }};",
            ok_val, tmp, expr_ty, expr_ty, ret_en
        ));
    } else {
        scope.pre_stmts.push(format!(
            "let {} = match {} {{ {}::Ok(__v) => __v, {}::Err(__e) => {{ return {}::Err(__e); }} }};",
            ok_val, tmp, expr_ty, expr_ty, ret_en
        ));
    }
    ok_val
}

pub fn infer_expr_ty(expr: &syn::Expr, ctx: &LowerCtx, scope: &FnScope) -> Option<String> {
    match expr {
        syn::Expr::Lit(el) => match &el.lit {
            syn::Lit::Int(_) => Some("i64".into()),
            syn::Lit::Float(_) => Some("f64".into()),
            syn::Lit::Bool(_) => Some("bool".into()),
            syn::Lit::Str(_) | syn::Lit::Char(_) => Some("str".into()),
            _ => None,
        },
        syn::Expr::Path(ep) => {
            let id = ep.path.segments.last()?.ident.to_string();
            scope.lookup_ty(&id).map(str::to_string).or_else(|| ctx.consts.get(&id).map(|(t, _)| t.clone()))
        }
        syn::Expr::Call(c) => {
            let syn::Expr::Path(ep) = &*c.func else { return None };
            let id = ep.path.segments.last()?.ident.to_string();
            if matches!(id.as_str(), "to_str" | "format") { return Some("str".into()); }
            ctx.fn_ret_types.get(&id).cloned()
        }
        syn::Expr::Macro(m) => {
            let id = m.mac.path.segments.last()?.ident.to_string();
            if id == "format" { Some("str".into()) } else if id == "vec" { Some("Vec<i64>".into()) } else { None }
        }
        other => infer_compound_expr_ty(other, ctx, scope),
    }
}

fn infer_compound_expr_ty(expr: &syn::Expr, ctx: &LowerCtx, scope: &FnScope) -> Option<String> {
    match expr {
        syn::Expr::Struct(es) => {
            let sname = super::impls_ffi::sanitize_mock_ident(&es.path.segments.last()?.ident.to_string());
            if ctx.generic_structs.contains(&sname) {
                let c = es.fields.first().and_then(|fv| infer_expr_ty(&fv.expr, ctx, scope)).unwrap_or_else(|| "i64".into());
                Some(format!("{}_{}", sname, sanitize_type_ident(&c)))
            } else {
                Some(sname)
            }
        }
        syn::Expr::Field(ef) => {
            let base = infer_expr_ty(&ef.base, ctx, scope)?;
            let fnm = match &ef.member {
                syn::Member::Named(i) => i.to_string(),
                syn::Member::Unnamed(idx) => format!("f{}", idx.index),
            };
            ctx.struct_fields.get(&(base.trim_start_matches("&mut ").trim_start_matches('&').to_string(), fnm)).cloned()
        }
        syn::Expr::MethodCall(mc) => match mc.method.to_string().as_str() {
            "to_string" | "as_str" | "trim" | "to_json" | "to_hex" | "blake3_hex" | "to_utf8" => Some("str".into()),
            "len" | "count" | "sum" | "parse_i64" | "to_i64" => Some("i64".into()),
            "to_f64" | "sqrt" | "abs" | "parse_f64" => Some("f64".into()),
            "is_empty" | "contains" | "starts_with" | "any" | "all" | "is_some" | "is_none" | "is_ok" | "is_err" => Some("bool".into()),
            _ => None,
        },
        _ => None,
    }
}
