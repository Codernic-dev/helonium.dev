// Copyright (c) Tadeop. All rights reserved.
// Lowers `impl` blocks, synthesizes `MigMock` test doubles, and extracts `TierCFfiBridge` functions.

use std::collections::BTreeMap;

use crate::audit::ParsedModule;
use crate::model::*;
use super::context::{FnScope, LowerCtx};
use super::exprs::lower_expr;
use super::items::{has_mock_prefix, lower_fn_item, FnOrigin};
use super::traits_ioc::{camel_to_snake, pat_ident_name};
use super::types::lower_type;

pub fn harvest_service_new_defaults(modules: &[ParsedModule], ctx: &mut LowerCtx) {
    for m in modules {
        for item in &m.items {
            let syn::Item::Impl(imp) = item else { continue };
            let target = self_type_ident(&imp.self_ty);
            if !ctx.service_layouts.contains_key(&target) { continue; }
            for ii in &imp.items {
                if let syn::ImplItem::Fn(mf) = ii {
                    if mf.sig.ident == "new" {
                        extract_ctor_literals(&target, &mf.block, ctx);
                    }
                }
            }
        }
    }
}

fn extract_ctor_literals(service_name: &str, block: &syn::Block, ctx: &mut LowerCtx) {
    let Some(syn::Stmt::Expr(syn::Expr::Struct(es), _)) = block.stmts.last() else { return };
    let mut updates = Vec::new();
    let mut dummy_scope = FnScope::default();
    for fv in &es.fields {
        let fname = match &fv.member {
            syn::Member::Named(i) => i.to_string(),
            syn::Member::Unnamed(idx) => format!("f{}", idx.index),
        };
        if matches!(fv.expr, syn::Expr::Lit(_) | syn::Expr::Unary(_)) {
            let val = lower_expr(&fv.expr, None, ctx, &mut dummy_scope);
            updates.push((fname, val));
        }
    }
    if let Some(layout) = ctx.service_layouts.get_mut(service_name) {
        for (fname, val) in updates {
            for entry in &mut layout.extracted_consts {
                if entry.0 == fname { entry.2 = val.clone(); }
            }
        }
    }
}

pub fn collect_mock_structs(modules: &[ParsedModule], ctx: &mut LowerCtx) -> BTreeMap<String, Vec<MigField>> {
    let mut map = BTreeMap::new();
    let empty = BTreeMap::new();
    for m in modules {
        for item in &m.items {
            if let syn::Item::Struct(s) = item {
                let sname = s.ident.to_string();
                if has_mock_prefix(&sname) || m.is_test_mod {
                    let mut fields = Vec::new();
                    if let syn::Fields::Named(n) = &s.fields {
                        for f in &n.named {
                            let fnm = f.ident.as_ref().map(|i| i.to_string()).unwrap_or_default();
                            fields.push(MigField {
                                is_pub: true, is_inject: false, name: fnm,
                                ty: lower_type(&f.ty, ctx, &empty).helo,
                            });
                        }
                    }
                    map.insert(sname, fields);
                }
            }
        }
    }
    map
}

pub fn lower_impl_block(
    m: &ParsedModule,
    imp: &syn::ItemImpl,
    mock_fields: &BTreeMap<String, Vec<MigField>>,
    ctx: &mut LowerCtx,
    proj: &mut MigProject,
) {
    let target = self_type_ident(&imp.self_ty);
    let is_service = ctx.service_layouts.contains_key(&target);
    let trait_port = imp.trait_.as_ref().and_then(|(_, p, _)| {
        let tr = p.segments.last()?.ident.to_string();
        Some(ctx.traits_to_ports.get(&tr).cloned().unwrap_or_else(|| format!("{}Port", tr)))
    });

    if let Some(port_name) = &trait_port {
        if has_mock_prefix(&target) || m.is_test_mod {
            let fields = mock_fields.get(&target).cloned().unwrap_or_default();
            let mut methods = Vec::new();
            for ii in &imp.items {
                if let syn::ImplItem::Fn(mf) = ii {
                    let orig = FnOrigin { stem: &m.stem, is_test_mod: false, owner: Some(&target), impl_port: Some(port_name), vis_pub: true };
                    let mut f = lower_fn_item(orig, &mf.attrs, &mf.sig, &mf.block, &BTreeMap::new(), ctx);
                    f.role = MigRole::Mock;
                    methods.push(f);
                }
            }
            let stem = camel_to_snake(port_name.strip_suffix("Port").unwrap_or(port_name));
            let clean_mock_name = sanitize_mock_ident(&target);
            proj.mocks.push(MigMock {
                module_stem: stem, name: clean_mock_name, port_name: port_name.clone(), fields, methods,
            });
            return;
        }
    }

    for ii in &imp.items {
        if let syn::ImplItem::Fn(mf) = ii {
            if is_service && mf.sig.ident == "new" { continue; }
            let vis_pub = matches!(mf.vis, syn::Visibility::Public(_)) || trait_port.is_some();
            let orig = FnOrigin { stem: &m.stem, is_test_mod: m.is_test_mod, owner: Some(&target), impl_port: trait_port.as_deref(), vis_pub };
            let mut f = lower_fn_item(orig, &mf.attrs, &mf.sig, &mf.block, &BTreeMap::new(), ctx);
            if f.self_mode.is_none() && f.name == "new" && !is_service {
                replace_self_ty_in_fn(&mut f, &target);
            }
            proj.funcs.push(f);
        }
    }
}

fn replace_self_ty_in_fn(f: &mut MigFn, target: &str) {
    if f.ret_ty.as_deref() == Some("Self") {
        f.ret_ty = Some(target.to_string());
    }
    for line in &mut f.body_lines {
        *line = line.replace("Self {", &format!("{} {{", target)).replace("Self::", &format!("{}::", target));
    }
}

pub fn extract_ffi_bridge_fn(f: &syn::ItemFn, ctx: &mut LowerCtx) -> FfiBridgeFn {
    let fname = f.sig.ident.to_string();
    let empty = BTreeMap::new();
    let mut params = Vec::new();
    for input in &f.sig.inputs {
        if let syn::FnArg::Typed(pt) = input {
            let pnm = pat_ident_name(&pt.pat);
            let helo_t = ffi_scalar_safe(&lower_type(&pt.ty, ctx, &empty).helo);
            let rust_t = helo_to_c_rust_ty(&helo_t);
            params.push((pnm, rust_t, helo_t));
        }
    }
    let (ret_rust_ty, ret_helo_ty) = match &f.sig.output {
        syn::ReturnType::Default => (None, None),
        syn::ReturnType::Type(_, rty) => {
            let h = ffi_scalar_safe(&lower_type(rty, ctx, &empty).helo);
            if h == "()" { (None, None) } else { (Some(helo_to_c_rust_ty(&h)), Some(h)) }
        }
    };
    if let Some(rh) = &ret_helo_ty { ctx.fn_ret_types.insert(fname.clone(), rh.clone()); }
    let raw = quote::ToTokens::to_token_stream(f).to_string();
    FfiBridgeFn { name: fname, params, ret_rust_ty, ret_helo_ty, original_rust_src: raw }
}

fn ffi_scalar_safe(h: &str) -> String {
    if matches!(h, "i64" | "f64" | "bool" | "()") { h.into() } else { "i64".into() }
}

fn helo_to_c_rust_ty(h: &str) -> String {
    match h { "f64" => "f64".into(), "bool" => "bool".into(), _ => "i64".into() }
}

pub fn self_type_ident(ty: &syn::Type) -> String {
    if let syn::Type::Path(tp) = ty {
        if let Some(seg) = tp.path.segments.last() {
            return seg.ident.to_string();
        }
    }
    "Target".into()
}

pub fn sanitize_mock_ident(name: &str) -> String {
    if has_mock_prefix(name) {
        for p in ["Mock", "Fake", "Dummy", "Stub", "mock_", "fake_", "dummy_", "stub_"] {
            if let Some(rest) = name.strip_prefix(p) {
                if !rest.is_empty() { return format!("{}Mock", rest); }
            }
        }
    }
    name.to_string()
}
