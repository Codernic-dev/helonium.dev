// Copyright (c) Tadeop. All rights reserved.
// Pattern qualification and multi-field enum payload destructuring helpers.

use super::context::{FnScope, LowerCtx};
use super::traits_ioc::pat_ident_name;

pub fn lower_pat_str(
    pat: &syn::Pat,
    scrut_ty: Option<&str>,
    ctx: &mut LowerCtx,
) -> (String, Option<(String, String)>) {
    match pat {
        syn::Pat::Wild(_) => ("_".into(), None),
        syn::Pat::Lit(pl) => (quote::ToTokens::to_token_stream(&pl.lit).to_string(), None),
        syn::Pat::Ident(pi) => {
            let id = pi.ident.to_string();
            if id == "None" {
                let en = resolve_std_enum("None", scrut_ty, ctx);
                return (format!("{}::None", en), None);
            }
            ("_".into(), None)
        }
        syn::Pat::Path(pp) => (qualify_pat_path(&pp.path, scrut_ty, ctx), None),
        syn::Pat::TupleStruct(ts) => {
            let q = qualify_pat_path(&ts.path, scrut_ty, ctx);
            if ts.elems.len() == 1 {
                let b = pat_ident_name(&ts.elems[0]);
                let bty = infer_variant_payload_ty(&q, ctx);
                (format!("{}({})", q, b), Some((b, bty)))
            } else {
                (format!("{}(__payload)", q), Some(("__payload".into(), "i64".into())))
            }
        }
        syn::Pat::Struct(ps) => {
            let q = qualify_pat_path(&ps.path, scrut_ty, ctx);
            (format!("{}(__payload)", q), Some(("__payload".into(), "i64".into())))
        }
        _ => ("_".into(), None),
    }
}

pub fn extract_payload_bindings(
    pat: &syn::Pat,
    scrut_ty: Option<&str>,
    ctx: &LowerCtx,
    scope: &mut FnScope,
) -> Vec<String> {
    let _ = (scrut_ty, ctx);
    let mut lines = Vec::new();
    match pat {
        syn::Pat::Struct(ps) => {
            for fp in &ps.fields {
                let fname = match &fp.member {
                    syn::Member::Named(i) => i.to_string(),
                    syn::Member::Unnamed(idx) => format!("f{}", idx.index),
                };
                let bname = pat_ident_name(&fp.pat);
                scope.locals.insert(bname.clone(), "i64".into());
                lines.push(format!("let {} = __payload.{};", bname, fname));
            }
        }
        syn::Pat::TupleStruct(ts) if ts.elems.len() > 1 => {
            for (i, el) in ts.elems.iter().enumerate() {
                let bname = pat_ident_name(el);
                if bname != "_unused" && bname != "_" {
                    scope.locals.insert(bname.clone(), "i64".into());
                    lines.push(format!("let {} = __payload.f{};", bname, i));
                }
            }
        }
        _ => {}
    }
    lines
}

pub fn qualify_pat_path(p: &syn::Path, scrut_ty: Option<&str>, ctx: &LowerCtx) -> String {
    let segs: Vec<String> = p.segments.iter().map(|s| s.ident.to_string()).collect();
    if segs.len() >= 2 {
        let (en, var) = (&segs[segs.len() - 2], &segs[segs.len() - 1]);
        if en == "Option" || en == "Result" {
            return format!("{}::{}", resolve_std_enum(var, scrut_ty, ctx), var);
        }
        return format!("{}::{}", en, var);
    }
    let var = segs.first().map(|s| s.as_str()).unwrap_or("_");
    if matches!(var, "Some" | "None" | "Ok" | "Err") {
        return format!("{}::{}", resolve_std_enum(var, scrut_ty, ctx), var);
    }
    if let Some(owner) = ctx.variant_owner.get(var) {
        return format!("{}::{}", owner, var);
    }
    var.to_string()
}

pub fn resolve_std_enum(variant: &str, scrut_ty: Option<&str>, ctx: &LowerCtx) -> String {
    if let Some(st) = scrut_ty {
        let base = st.trim_start_matches('&');
        if base.starts_with("Option") || base.starts_with("Result") {
            return base.to_string();
        }
    }
    if matches!(variant, "Some" | "None") {
        ctx.option_types.keys().next().cloned().unwrap_or_else(|| "OptionI64".into())
    } else {
        ctx.result_types.keys().next().cloned().unwrap_or_else(|| "ResultI64".into())
    }
}

fn infer_variant_payload_ty(qpat: &str, ctx: &LowerCtx) -> String {
    if let Some((en, _)) = qpat.split_once("::") {
        if let Some(t) = ctx.option_types.get(en) { return t.clone(); }
        if let Some(t) = ctx.result_types.get(en) {
            return if qpat.ends_with("::Err") { "str".into() } else { t.clone() };
        }
    }
    "i64".into()
}
