// Copyright (c) Tadeop. All rights reserved.
// Lowers top-level structs, enums, functions, and mock test-doubles.

use std::collections::BTreeMap;

use crate::model::*;
use super::context::{EnumPayloadInfo, FnScope, LowerCtx};
use super::generics::extract_trait_bound_map;
use super::stmts::lower_block_lines;
use super::traits_ioc::{camel_to_snake, default_literal_for_ty, pat_ident_name};
use super::types::lower_type;

pub fn lower_struct_decl(
    stem: &str, s: &syn::ItemStruct, generic_bind: &BTreeMap<String, String>,
    name_override: Option<String>, ctx: &mut LowerCtx,
) -> Option<MigStruct> {
    let sname = name_override.unwrap_or_else(|| s.ident.to_string());
    if has_mock_prefix(&sname) { return None; }
    let (derive_copy_attr, derive_json_attr) = parse_rust_derives(&s.attrs);
    if let Some(layout) = ctx.service_layouts.get(&sname).cloned() {
        let fields = layout.port_fields.iter().map(|(fnm, fty, _)| MigField {
            is_pub: false, is_inject: true, name: fnm.clone(), ty: fty.clone(),
        }).collect();
        return Some(MigStruct {
            role: MigRole::Domain, module_stem: stem.into(), is_pub: true, is_service: true,
            derive_copy: false, derive_json: false, name: sname, fields,
            extracted_consts: layout.extracted_consts,
        });
    }
    let mut bound_map = extract_trait_bound_map(&s.generics, ctx);
    bound_map.extend(generic_bind.iter().map(|(k, v)| (k.clone(), v.clone())));
    let fields = collect_struct_fields(&s.fields, &bound_map, ctx);
    for f in &fields { ctx.struct_fields.insert((sname.clone(), f.name.clone()), f.ty.clone()); }
    let derive_copy = derive_copy_attr && fields.iter().all(|f| ctx.is_copy_ty(&f.ty));
    if derive_copy { ctx.copy_types.insert(sname.clone()); }
    let json_ok = fields.iter().all(|f| matches!(f.ty.as_str(), "i64" | "f64" | "bool" | "str") || ctx.json_structs.contains(&f.ty));
    let derive_json = derive_json_attr && json_ok;
    if derive_json { ctx.json_structs.insert(sname.clone()); }
    let role = if fields.iter().any(|f| matches!(f.ty.as_str(), "Db" | "Server")) { MigRole::Adapter } else { MigRole::Domain };
    Some(MigStruct {
        role, module_stem: stem.into(), is_pub: true, is_service: false,
        derive_copy, derive_json, name: sname, fields, extracted_consts: Vec::new(),
    })
}

fn collect_struct_fields(
    sfields: &syn::Fields, bound_map: &BTreeMap<String, String>, ctx: &mut LowerCtx,
) -> Vec<MigField> {
    let mut out = match sfields {
        syn::Fields::Named(n) => n.named.iter().map(|f| MigField {
            is_pub: true, is_inject: false, name: f.ident.as_ref().map(|i| i.to_string()).unwrap_or_default(),
            ty: lower_type(&f.ty, ctx, bound_map).helo,
        }).collect(),
        syn::Fields::Unnamed(u) => u.unnamed.iter().enumerate().map(|(i, f)| MigField {
            is_pub: true, is_inject: false, name: format!("f{}", i), ty: lower_type(&f.ty, ctx, bound_map).helo,
        }).collect(),
        syn::Fields::Unit => Vec::new(),
    };
    if out.is_empty() { out.push(MigField { is_pub: true, is_inject: false, name: "_tag".into(), ty: "i64".into() }); }
    out
}

pub fn lower_enum_decl(stem: &str, e: &syn::ItemEnum, ctx: &mut LowerCtx) -> MigEnum {
    let ename = e.ident.to_string();
    let (derive_copy_attr, _) = parse_rust_derives(&e.attrs);
    let empty = BTreeMap::new();
    let mut variants = Vec::new();
    for v in &e.variants {
        let vname = v.ident.to_string();
        ctx.enum_variants.entry(ename.clone()).or_default().insert(vname.clone());
        ctx.variant_owner.entry(vname.clone()).or_insert_with(|| ename.clone());
        let payload_ty = lower_variant_payload(stem, &ename, v, &empty, ctx);
        variants.push(MigVariant { name: vname, payload_ty });
    }
    let derive_copy = derive_copy_attr && variants.iter().all(|v| v.payload_ty.as_deref().is_none_or(|t| ctx.is_copy_ty(t)));
    if derive_copy { ctx.copy_types.insert(ename.clone()); }
    MigEnum { module_stem: stem.into(), is_pub: true, derive_copy, name: ename, variants }
}

fn lower_variant_payload(
    stem: &str, ename: &str, v: &syn::Variant, empty: &BTreeMap<String, String>, ctx: &mut LowerCtx,
) -> Option<String> {
    let vname = v.ident.to_string();
    match &v.fields {
        syn::Fields::Unit => None,
        syn::Fields::Unnamed(u) if u.unnamed.len() == 1 => Some(lower_type(&u.unnamed[0].ty, ctx, empty).helo),
        syn::Fields::Unnamed(_) | syn::Fields::Named(_) => {
            let is_tuple = matches!(v.fields, syn::Fields::Unnamed(_));
            let pstruct = format!("{}{}Payload", ename, vname);
            let fields = collect_struct_fields(&v.fields, empty, ctx);
            let fnames = fields.iter().map(|f| f.name.clone()).collect();
            let all_copy = fields.iter().all(|f| ctx.is_copy_ty(&f.ty));
            if all_copy { ctx.copy_types.insert(pstruct.clone()); }
            ctx.multi_payloads.insert((ename.into(), vname), EnumPayloadInfo {
                payload_struct: pstruct.clone(), field_names: fnames, is_tuple,
            });
            ctx.synth_structs.push(MigStruct {
                role: MigRole::Domain, module_stem: stem.into(), is_pub: true, is_service: false,
                derive_copy: all_copy, derive_json: false, name: pstruct.clone(), fields, extracted_consts: Vec::new(),
            });
            Some(pstruct)
        }
    }
}

#[derive(Clone, Copy)]
pub struct FnOrigin<'a> {
    pub stem: &'a str, pub is_test_mod: bool, pub owner: Option<&'a str>,
    pub impl_port: Option<&'a str>, pub vis_pub: bool,
}

pub fn lower_fn_item(
    o: FnOrigin<'_>, attrs: &[syn::Attribute], sig: &syn::Signature,
    block: &syn::Block, generic_bind: &BTreeMap<String, String>, ctx: &mut LowerCtx,
) -> MigFn {
    let fname = sig.ident.to_string();
    let qname = o.owner.map_or_else(|| fname.clone(), |ow| format!("{}::{}", ow, fname));
    let caps = ctx.fn_taint.get(&qname).copied().unwrap_or_default();
    let is_test = attrs.iter().any(|a| a.path().is_ident("test"));
    let is_export = attrs.iter().any(|a| a.path().is_ident("no_mangle") || a.path().is_ident("export"));
    let mut bound_map = extract_trait_bound_map(&sig.generics, ctx);
    bound_map.extend(generic_bind.iter().map(|(k, v)| (k.clone(), v.clone())));

    let mut scope = FnScope { self_struct: o.owner.map(str::to_string), ..Default::default() };
    let (self_mode, params, requires) = lower_sig_params(sig, o.impl_port.is_some(), &bound_map, &mut scope, ctx);
    let ret_ty = lower_ret_ty(&sig.output, &bound_map, ctx);
    scope.ret_ty = ret_ty.clone();
    if let Some(r) = &ret_ty { ctx.fn_ret_types.insert(fname.clone(), r.clone()); }
    let mut body_lines = lower_block_lines(block, ctx, &mut scope);
    if body_lines.is_empty() {
        body_lines.push(ret_ty.as_deref().map(default_literal_for_ty).unwrap_or_else(|| "let _ok = 0;".into()));
    }
    let role = classify_fn_role(&fname, is_test, o.is_test_mod, o.owner, o.impl_port, caps, ctx);
    let is_pure = role == MigRole::Domain && o.owner.is_none() && o.impl_port.is_none() && !is_test && caps.is_pure();
    let mod_stem = if role == MigRole::Main { "main".into() } else { camel_to_snake(o.stem) };
    MigFn {
        role, module_stem: mod_stem, is_pub: o.vis_pub || o.owner.is_some() || o.impl_port.is_some(),
        is_pure, is_test, is_export, impl_target: o.owner.map(str::to_string),
        impl_port: o.impl_port.map(str::to_string), self_mode, name: fname, params, ret_ty,
        requires, ensures: None, body_lines, caps,
    }
}

fn lower_ret_ty(out: &syn::ReturnType, bound_map: &BTreeMap<String, String>, ctx: &mut LowerCtx) -> Option<String> {
    match out {
        syn::ReturnType::Default => None,
        syn::ReturnType::Type(_, rty) => {
            let h = lower_type(rty, ctx, bound_map).helo;
            if h == "()" { None } else { Some(h) }
        }
    }
}

fn lower_sig_params(
    sig: &syn::Signature, is_port_impl: bool, bound_map: &BTreeMap<String, String>,
    scope: &mut FnScope, ctx: &mut LowerCtx,
) -> (Option<bool>, Vec<MigParam>, Option<String>) {
    let (mut self_mode, mut params, mut reqs) = (None, Vec::new(), Vec::new());
    for input in &sig.inputs {
        match input {
            syn::FnArg::Receiver(r) => self_mode = Some(r.mutability.is_some()),
            syn::FnArg::Typed(pt) => {
                let mutable = matches!(&*pt.pat, syn::Pat::Ident(pi) if pi.mutability.is_some());
                let pname = pat_ident_name(&pt.pat);
                let lt = lower_type(&pt.ty, ctx, bound_map);
                scope.locals.insert(pname.clone(), lt.helo.clone());
                if lt.is_unsigned && !is_port_impl && !pname.starts_with('_') {
                    reqs.push(format!("{} >= 0", pname));
                }
                params.push(MigParam { name: pname, mutable, ty: lt.helo, unsigned_bound: lt.is_unsigned });
            }
        }
    }
    (self_mode, params, if reqs.is_empty() { None } else { Some(reqs.join(" && ")) })
}

fn classify_fn_role(
    fname: &str, is_test: bool, is_test_mod: bool, owner: Option<&str>,
    impl_port: Option<&str>, caps: CapabilityFlags, ctx: &LowerCtx,
) -> MigRole {
    if fname == "main" && !is_test { return MigRole::Main; }
    if is_test || is_test_mod { return if caps.is_pure() { MigRole::UnitTest } else { MigRole::IntegTest }; }
    if impl_port.is_some() { return MigRole::Adapter; }
    if owner.is_some_and(|o| ctx.service_layouts.contains_key(o)) { return MigRole::Domain; }
    if caps.is_pure() { MigRole::Domain } else { MigRole::Adapter }
}

pub fn has_mock_prefix(name: &str) -> bool {
    let lower = name.to_ascii_lowercase();
    ["mock", "fake", "dummy", "stub"].iter().any(|p| lower.starts_with(p))
}

fn parse_rust_derives(attrs: &[syn::Attribute]) -> (bool, bool) {
    let s: String = attrs.iter().filter(|a| a.path().is_ident("derive"))
        .map(|a| quote::ToTokens::to_token_stream(a).to_string()).collect();
    (s.contains("Copy"), s.contains("Serialize") || s.contains("Deserialize") || s.contains("Json"))
}
