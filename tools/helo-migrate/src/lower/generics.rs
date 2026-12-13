// Copyright (c) Tadeop. All rights reserved.
// Generic struct/function concrete instantiation collector and monomorphizer.

use std::collections::{BTreeMap, BTreeSet};
use syn::visit::{self, Visit};

use crate::audit::ParsedModule;
use super::context::{sanitize_type_ident, LowerCtx};
use super::types::lower_type;

#[derive(Default)]
pub struct GenericRegistry {
    pub struct_templates: BTreeMap<String, (String, syn::ItemStruct)>,
    pub fn_templates: BTreeMap<String, (String, syn::ItemFn)>,
    pub struct_insts: BTreeMap<String, BTreeSet<String>>,
    pub fn_insts: BTreeMap<String, BTreeSet<String>>,
}

pub fn collect_generics(modules: &[ParsedModule], ctx: &mut LowerCtx) -> GenericRegistry {
    let mut reg = GenericRegistry::default();
    for m in modules {
        for item in &m.items {
            match item {
                syn::Item::Struct(s) if has_non_trait_type_param(&s.generics, ctx) => {
                    let nm = s.ident.to_string();
                    ctx.generic_structs.insert(nm.clone());
                    reg.struct_templates.insert(nm, (m.stem.clone(), s.clone()));
                }
                syn::Item::Fn(f) if has_non_trait_type_param(&f.sig.generics, ctx) => {
                    let nm = f.sig.ident.to_string();
                    ctx.generic_fns.insert(nm.clone());
                    reg.fn_templates.insert(nm, (m.stem.clone(), f.clone()));
                }
                _ => {}
            }
        }
    }
    let mut finder = InstFinder { ctx, reg: &mut reg };
    for m in modules {
        for item in &m.items {
            finder.visit_item(item);
        }
    }
    for name in reg.struct_templates.keys().cloned().collect::<Vec<_>>() {
        reg.struct_insts.entry(name).or_default().insert("i64".to_string());
    }
    for name in reg.fn_templates.keys().cloned().collect::<Vec<_>>() {
        reg.fn_insts.entry(name).or_default().insert("i64".to_string());
    }
    reg
}

pub fn has_non_trait_type_param(generics: &syn::Generics, ctx: &LowerCtx) -> bool {
    let mut has_plain = false;
    for p in &generics.params {
        if let syn::GenericParam::Type(tp) = p {
            let bound_to_port = tp.bounds.iter().any(|b| {
                if let syn::TypeParamBound::Trait(tb) = b {
                    tb.path.segments.last().is_some_and(|s| ctx.traits_to_ports.contains_key(&s.ident.to_string()))
                } else {
                    false
                }
            });
            if !bound_to_port {
                has_plain = true;
            }
        }
    }
    has_plain
}

pub fn extract_trait_bound_map(generics: &syn::Generics, ctx: &LowerCtx) -> BTreeMap<String, String> {
    let mut map = BTreeMap::new();
    for p in &generics.params {
        if let syn::GenericParam::Type(tp) = p {
            for b in &tp.bounds {
                if let syn::TypeParamBound::Trait(tb) = b {
                    if let Some(seg) = tb.path.segments.last() {
                        if let Some(port) = ctx.traits_to_ports.get(&seg.ident.to_string()) {
                            let need_mut = ctx.port_needs_mut.get(port).copied().unwrap_or(false);
                            let pfx = if need_mut { "&mut " } else { "&" };
                            map.insert(tp.ident.to_string(), format!("{}{}", pfx, port));
                        }
                    }
                }
            }
        }
    }
    for wc in generics.where_clause.iter().flat_map(|w| &w.predicates) {
        if let syn::WherePredicate::Type(pt) = wc {
            let param_name = quote::ToTokens::to_token_stream(&pt.bounded_ty).to_string().trim().to_string();
            for b in &pt.bounds {
                if let syn::TypeParamBound::Trait(tb) = b {
                    if let Some(seg) = tb.path.segments.last() {
                        if let Some(port) = ctx.traits_to_ports.get(&seg.ident.to_string()) {
                            let need_mut = ctx.port_needs_mut.get(port).copied().unwrap_or(false);
                            let pfx = if need_mut { "&mut " } else { "&" };
                            map.insert(param_name.clone(), format!("{}{}", pfx, port));
                        }
                    }
                }
            }
        }
    }
    map
}

pub fn mono_fn_name(base: &str, helo_ty: &str) -> String {
    format!("{}_{}", base, sanitize_type_ident(helo_ty).to_ascii_lowercase())
}

struct InstFinder<'a> {
    ctx: &'a mut LowerCtx,
    reg: &'a mut GenericRegistry,
}

impl<'a, 'ast> Visit<'ast> for InstFinder<'a> {
    fn visit_type_path(&mut self, tp: &'ast syn::TypePath) {
        if let Some(seg) = tp.path.segments.last() {
            let name = seg.ident.to_string();
            if self.reg.struct_templates.contains_key(&name) {
                if let syn::PathArguments::AngleBracketed(ab) = &seg.arguments {
                    for arg in &ab.args {
                        if let syn::GenericArgument::Type(inner) = arg {
                            let h = lower_type(inner, self.ctx, &BTreeMap::new()).helo;
                            if matches!(h.as_str(), "i64" | "f64" | "bool" | "str") {
                                self.reg.struct_insts.entry(name.clone()).or_default().insert(h);
                            }
                        }
                    }
                }
            }
        }
        visit::visit_type_path(self, tp);
    }

    fn visit_expr_struct(&mut self, es: &'ast syn::ExprStruct) {
        if let Some(seg) = es.path.segments.last() {
            let name = seg.ident.to_string();
            if self.reg.struct_templates.contains_key(&name) {
                for fv in &es.fields {
                    if let Some(h) = infer_lit_scalar(&fv.expr) {
                        self.reg.struct_insts.entry(name.clone()).or_default().insert(h);
                    }
                }
            }
        }
        visit::visit_expr_struct(self, es);
    }

    fn visit_expr_call(&mut self, call: &'ast syn::ExprCall) {
        if let syn::Expr::Path(ep) = &*call.func {
            if let Some(seg) = ep.path.segments.last() {
                let name = seg.ident.to_string();
                if self.reg.fn_templates.contains_key(&name) {
                    if let syn::PathArguments::AngleBracketed(ab) = &seg.arguments {
                        for arg in &ab.args {
                            if let syn::GenericArgument::Type(inner) = arg {
                                let h = lower_type(inner, self.ctx, &BTreeMap::new()).helo;
                                self.reg.fn_insts.entry(name.clone()).or_default().insert(h);
                            }
                        }
                    }
                    for arg_expr in &call.args {
                        if let Some(h) = infer_lit_scalar(arg_expr) {
                            self.reg.fn_insts.entry(name.clone()).or_default().insert(h);
                        }
                    }
                }
            }
        }
        visit::visit_expr_call(self, call);
    }
}

fn infer_lit_scalar(e: &syn::Expr) -> Option<String> {
    let syn::Expr::Lit(el) = e else { return None };
    match &el.lit {
        syn::Lit::Int(_) => Some("i64".into()),
        syn::Lit::Float(_) => Some("f64".into()),
        syn::Lit::Bool(_) => Some("bool".into()),
        syn::Lit::Str(_) | syn::Lit::Char(_) => Some("str".into()),
        _ => None,
    }
}
