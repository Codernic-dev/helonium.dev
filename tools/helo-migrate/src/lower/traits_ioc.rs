// Copyright (c) Tadeop. All rights reserved.
// Clean-Architecture IoC Remodeler: Rust `trait` -> Helonium `port` + `service` + `mock`.

use std::collections::BTreeMap;
use crate::audit::ParsedModule;
use crate::model::{MigParam, MigPort, MigPortMethod};
use super::context::{LowerCtx, ServiceLayout};
use super::generics::extract_trait_bound_map;
use super::types::lower_type;

pub fn register_traits_and_ports(modules: &[ParsedModule], ctx: &mut LowerCtx) -> Vec<MigPort> {
    for m in modules {
        for item in &m.items {
            if let syn::Item::Trait(tr) = item {
                let tname = tr.ident.to_string();
                let pname = if tname.ends_with("Port") { tname.clone() } else { format!("{}Port", tname) };
                ctx.traits_to_ports.insert(tname, pname.clone());
                let mut any_mut = false;
                for ti in &tr.items {
                    if let syn::TraitItem::Fn(tf) = ti {
                        let is_mut = sig_has_mut_self(&tf.sig);
                        any_mut |= is_mut;
                        ctx.port_method_mut.insert((pname.clone(), tf.sig.ident.to_string()), is_mut);
                    }
                }
                ctx.port_needs_mut.insert(pname, any_mut);
            }
        }
    }
    let mut ports = Vec::new();
    for m in modules {
        for item in &m.items {
            if let syn::Item::Trait(tr) = item {
                ports.push(lower_trait_to_port(&m.stem, tr, ctx));
            }
        }
    }
    ports
}

fn lower_trait_to_port(stem: &str, tr: &syn::ItemTrait, ctx: &mut LowerCtx) -> MigPort {
    let tname = tr.ident.to_string();
    let pname = ctx.traits_to_ports.get(&tname).cloned().unwrap_or_else(|| format!("{}Port", tname));
    let mut methods = Vec::new();
    let empty = BTreeMap::new();
    for ti in &tr.items {
        if let syn::TraitItem::Fn(tf) = ti {
            let mut_self = sig_has_mut_self(&tf.sig);
            let mut params = Vec::new();
            let mut req_clauses = Vec::new();
            for input in &tf.sig.inputs {
                if let syn::FnArg::Typed(pt) = input {
                    let pname_str = pat_ident_name(&pt.pat);
                    let lt = lower_type(&pt.ty, ctx, &empty);
                    if lt.is_unsigned {
                        req_clauses.push(format!("{} >= 0", pname_str));
                    }
                    params.push(MigParam {
                        name: pname_str, mutable: false, ty: lt.helo, unsigned_bound: lt.is_unsigned,
                    });
                }
            }
            let ret_ty = match &tf.sig.output {
                syn::ReturnType::Default => None,
                syn::ReturnType::Type(_, rty) => {
                    let lt = lower_type(rty, ctx, &empty);
                    if lt.helo == "()" { None } else { Some(lt.helo) }
                }
            };
            let requires = if req_clauses.is_empty() { None } else { Some(req_clauses.join(" && ")) };
            methods.push(MigPortMethod {
                name: tf.sig.ident.to_string(), mut_self, params, ret_ty, requires, ensures: None,
            });
        }
    }
    let port_stem = if stem == "main" || stem == "lib" || stem == "ports" {
        camel_to_snake(tname.strip_suffix("Port").unwrap_or(&tname))
    } else {
        stem.to_string()
    };
    MigPort { module_stem: port_stem, name: pname, methods }
}

pub fn precompute_service_layouts(modules: &[ParsedModule], ctx: &mut LowerCtx) {
    for m in modules {
        if m.is_test_mod { continue; }
        for item in &m.items {
            if let syn::Item::Struct(s) = item {
                let bound_map = extract_trait_bound_map(&s.generics, ctx);
                let syn::Fields::Named(named) = &s.fields else { continue };
                let mut port_fields = Vec::new();
                let mut non_port_fields = Vec::new();
                for f in &named.named {
                    let fname = f.ident.as_ref().map(|i| i.to_string()).unwrap_or_default();
                    let lt = lower_type(&f.ty, ctx, &bound_map);
                    if is_port_ref(&lt.helo, ctx) {
                        let is_mut = lt.helo.starts_with("&mut ");
                        port_fields.push((fname, lt.helo, is_mut));
                    } else {
                        non_port_fields.push((fname, lt.helo));
                    }
                }
                if !port_fields.is_empty() {
                    let extracted_consts = non_port_fields
                        .into_iter()
                        .map(|(n, ty)| {
                            let def = default_literal_for_ty(&ty);
                            (n, ty, def)
                        })
                        .collect();
                    ctx.service_layouts.insert(s.ident.to_string(), ServiceLayout {
                        port_fields, extracted_consts, ctor_param_order: Vec::new(),
                    });
                }
            }
        }
    }
}

fn is_port_ref(helo_ty: &str, ctx: &LowerCtx) -> bool {
    let base = helo_ty.trim_start_matches("&mut ").trim_start_matches('&');
    ctx.traits_to_ports.values().any(|p| p == base)
}

fn sig_has_mut_self(sig: &syn::Signature) -> bool {
    sig.inputs.first().is_some_and(|arg| {
        matches!(arg, syn::FnArg::Receiver(r) if r.mutability.is_some())
    })
}

pub fn pat_ident_name(pat: &syn::Pat) -> String {
    match pat {
        syn::Pat::Ident(pi) => pi.ident.to_string(),
        syn::Pat::Wild(_) => "_unused".to_string(),
        syn::Pat::Type(pt) => pat_ident_name(&pt.pat),
        _ => "_arg".to_string(),
    }
}

pub fn camel_to_snake(name: &str) -> String {
    let mut out = String::new();
    for (i, ch) in name.chars().enumerate() {
        if ch.is_ascii_uppercase() {
            if i > 0 { out.push('_'); }
            out.push(ch.to_ascii_lowercase());
        } else {
            out.push(ch);
        }
    }
    if out.is_empty() { "port_mod".into() } else { out }
}

pub fn default_literal_for_ty(ty: &str) -> String {
    match ty {
        "f64" => "0.0".into(),
        "bool" => "false".into(),
        "str" => "\"\"".into(),
        _ => "0".into(),
    }
}
