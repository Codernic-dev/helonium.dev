// Copyright (c) Tadeop. All rights reserved.
// Lowers Rust expressions, literals, paths, fields, and struct/enum initializers.

use super::calls_macros::{lower_call_expr, lower_method_call};
use super::context::{FnScope, LowerCtx};
pub use super::expr_infer::infer_expr_ty;
use super::expr_infer::{lower_cast_expr, lower_try_expr};
use super::macros::lower_macro_expr;
use super::patterns::resolve_std_enum;
use super::patterns_match::{format_inline_block, lower_if_expr, lower_match_expr};
use super::stmts::lower_block_lines;

pub fn lower_expr(
    expr: &syn::Expr,
    expected_ty: Option<&str>,
    ctx: &mut LowerCtx,
    scope: &mut FnScope,
) -> String {
    match expr {
        syn::Expr::Lit(el) => lower_lit(&el.lit),
        syn::Expr::Path(ep) => lower_path_expr(ep, expected_ty, ctx),
        syn::Expr::Field(ef) => lower_field_expr(ef, ctx, scope),
        syn::Expr::Struct(es) => lower_struct_init(es, ctx, scope),
        syn::Expr::Reference(er) => {
            let inner_ty = infer_expr_ty(&er.expr, ctx, scope);
            let inner = lower_expr(&er.expr, None, ctx, scope);
            if er.mutability.is_none() && inner_ty.as_deref() == Some("str") {
                return inner;
            }
            format!("{}{}", if er.mutability.is_some() { "&mut " } else { "&" }, inner)
        }
        syn::Expr::Unary(eu) => lower_unary_expr(eu, expected_ty, ctx, scope),
        syn::Expr::Binary(eb) => lower_binary_expr(eb, ctx, scope),
        syn::Expr::Paren(ep) => format!("({})", lower_expr(&ep.expr, expected_ty, ctx, scope)),
        syn::Expr::Group(eg) => lower_expr(&eg.expr, expected_ty, ctx, scope),
        syn::Expr::Cast(ec) => lower_cast_expr(ec, ctx, scope),
        syn::Expr::Call(ec) => lower_call_expr(ec, expected_ty, ctx, scope),
        syn::Expr::MethodCall(mc) => lower_method_call(mc, ctx, scope),
        syn::Expr::Macro(em) => lower_macro_expr(em, expected_ty, ctx, scope),
        syn::Expr::If(ei) => lower_if_expr(ei, expected_ty, ctx, scope),
        syn::Expr::Match(em) => lower_match_expr(em, expected_ty, ctx, scope),
        syn::Expr::Block(eb) => format_inline_block(&lower_block_lines(&eb.block, ctx, scope)),
        syn::Expr::Try(et) => lower_try_expr(et, ctx, scope),
        syn::Expr::Index(ei) => format!("{}.get({})", lower_expr(&ei.expr, None, ctx, scope), lower_expr(&ei.index, Some("i64"), ctx, scope)),
        syn::Expr::Await(ea) => format!("{}.await()", lower_expr(&ea.base, None, ctx, scope)),
        syn::Expr::Tuple(t) if t.elems.is_empty() => "()".into(),
        _ => "0".into(),
    }
}

fn lower_lit(lit: &syn::Lit) -> String {
    match lit {
        syn::Lit::Int(li) => li.base10_digits().to_string(),
        syn::Lit::Float(lf) => {
            let d = lf.base10_digits();
            if d.contains('.') { d.to_string() } else { format!("{}.0", d) }
        }
        syn::Lit::Bool(lb) => lb.value.to_string(),
        syn::Lit::Str(ls) => format!("{:?}", ls.value()),
        syn::Lit::Char(lc) => format!("{:?}", lc.value().to_string()),
        _ => "0".into(),
    }
}

fn lower_path_expr(ep: &syn::ExprPath, expected_ty: Option<&str>, ctx: &LowerCtx) -> String {
    let segs: Vec<String> = ep.path.segments.iter().map(|s| s.ident.to_string()).collect();
    if segs.len() == 1 {
        let id = &segs[0];
        if id == "None" {
            return format!("{}::None", resolve_std_enum("None", expected_ty, ctx));
        }
        if let Some((_, val)) = ctx.consts.get(id) { return val.clone(); }
        return id.clone();
    }
    let (prev, last) = (&segs[segs.len() - 2], &segs[segs.len() - 1]);
    if prev == "Option" && last == "None" {
        return format!("{}::None", resolve_std_enum("None", expected_ty, ctx));
    }
    if let Some((_, val)) = ctx.consts.get(last) { return val.clone(); }
    format!("{}::{}", prev, last)
}

fn lower_field_expr(ef: &syn::ExprField, ctx: &mut LowerCtx, scope: &mut FnScope) -> String {
    let fname = match &ef.member {
        syn::Member::Named(i) => i.to_string(),
        syn::Member::Unnamed(idx) => format!("f{}", idx.index),
    };
    if let syn::Expr::Path(ep) = &*ef.base {
        if ep.path.is_ident("self") {
            if let Some(owner) = &scope.self_struct {
                if let Some(layout) = ctx.service_layouts.get(owner) {
                    if let Some((_, _, val)) = layout.extracted_consts.iter().find(|(n, _, _)| n == &fname) {
                        return val.clone();
                    }
                }
            }
        }
    }
    format!("{}.{}", lower_expr(&ef.base, None, ctx, scope), fname)
}

fn lower_struct_init(es: &syn::ExprStruct, ctx: &mut LowerCtx, scope: &mut FnScope) -> String {
    let segs: Vec<String> = es.path.segments.iter().map(|s| s.ident.to_string()).collect();
    let mut rendered_fields = Vec::new();
    for fv in &es.fields {
        let fnm = match &fv.member {
            syn::Member::Named(i) => i.to_string(),
            syn::Member::Unnamed(idx) => format!("f{}", idx.index),
        };
        rendered_fields.push((fnm, lower_expr(&fv.expr, None, ctx, scope)));
    }
    if segs.len() >= 2 {
        let (en, var) = (&segs[segs.len() - 2], &segs[segs.len() - 1]);
        if let Some(info) = ctx.multi_payloads.get(&(en.clone(), var.clone())).cloned() {
            let body = rendered_fields.iter().map(|(k, v)| format!("{}: {}", k, v)).collect::<Vec<_>>().join(", ");
            return format!("{}::{}({} {{ {} }})", en, var, info.payload_struct, body);
        }
    }
    let mut sname = super::impls_ffi::sanitize_mock_ident(&segs.last().cloned().unwrap_or_default());
    if ctx.generic_structs.contains(&sname) {
        let concrete = es.fields.first().and_then(|fv| infer_expr_ty(&fv.expr, ctx, scope)).unwrap_or_else(|| "i64".into());
        sname = format!("{}_{}", sname, super::context::sanitize_type_ident(&concrete));
    }
    if let Some(layout) = ctx.service_layouts.get(&sname).cloned() {
        let wire_args: Vec<String> = layout.port_fields.iter().filter_map(|(pf, _, need_mut)| {
            rendered_fields.iter().find(|(k, _)| k == pf).map(|(_, v)| ensure_borrow_arg(v, *need_mut))
        }).collect();
        return format!("{}::wire({})", sname, wire_args.join(", "));
    }
    let body = rendered_fields.iter().map(|(k, v)| format!("{}: {}", k, v)).collect::<Vec<_>>().join(", ");
    format!("{} {{ {} }}", sname, body)
}

fn lower_unary_expr(eu: &syn::ExprUnary, expected_ty: Option<&str>, ctx: &mut LowerCtx, scope: &mut FnScope) -> String {
    match eu.op {
        syn::UnOp::Deref(_) => lower_expr(&eu.expr, expected_ty, ctx, scope),
        syn::UnOp::Not(_) => format!("!{}", lower_expr(&eu.expr, Some("bool"), ctx, scope)),
        syn::UnOp::Neg(_) => format!("-{}", lower_expr(&eu.expr, expected_ty, ctx, scope)),
        _ => lower_expr(&eu.expr, expected_ty, ctx, scope),
    }
}

fn lower_binary_expr(eb: &syn::ExprBinary, ctx: &mut LowerCtx, scope: &mut FnScope) -> String {
    let lhs = lower_expr(&eb.left, None, ctx, scope);
    let rhs = lower_expr(&eb.right, None, ctx, scope);
    let op = quote::ToTokens::to_token_stream(&eb.op).to_string();
    format!("{} {} {}", lhs, op, rhs)
}

pub fn ensure_borrow_arg(val: &str, need_mut: bool) -> String {
    let trimmed = val.trim();
    if trimmed.starts_with('&') { return trimmed.to_string(); }
    if need_mut { format!("&mut {}", trimmed) } else { format!("&{}", trimmed) }
}
