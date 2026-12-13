// Copyright (c) Tadeop. All rights reserved.
// Multi-pass orchestrator lowering a `ParsedRustCrate` into `MigProject` (MigIR).

pub mod calls_macros;
pub mod context;
pub mod expr_infer;
pub mod exprs;
pub mod generics;
pub mod impls_ffi;
pub mod items;
pub mod iterators;
pub mod loops;
pub mod macros;
pub mod patterns;
pub mod patterns_match;
pub mod stmts;
pub mod traits_ioc;
pub mod types;

use std::collections::BTreeMap;

use crate::audit::ParsedRustCrate;
use crate::model::{MigrationTier, MigProject};
use context::{sanitize_type_ident, FnScope, LowerCtx};
use exprs::lower_expr;
use generics::{collect_generics, has_non_trait_type_param, mono_fn_name};
use impls_ffi::{collect_mock_structs, extract_ffi_bridge_fn, harvest_service_new_defaults, lower_impl_block};
use items::{has_mock_prefix, lower_enum_decl, lower_fn_item, lower_struct_decl, FnOrigin};
use traits_ioc::{precompute_service_layouts, register_traits_and_ports};
use types::lower_type;

pub fn lower_crate_to_mig(parsed: &ParsedRustCrate) -> MigProject {
    let mut ctx = LowerCtx {
        fn_taint: parsed.fn_taint.clone(),
        fn_tier: parsed.fn_tier.clone(),
        ..Default::default()
    };
    collect_aliases_and_consts(parsed, &mut ctx);
    let ports = register_traits_and_ports(&parsed.modules, &mut ctx);
    precompute_service_layouts(&parsed.modules, &mut ctx);
    harvest_service_new_defaults(&parsed.modules, &mut ctx);
    let gen_reg = collect_generics(&parsed.modules, &mut ctx);
    let mock_fields = collect_mock_structs(&parsed.modules, &mut ctx);

    let mut proj = MigProject {
        name: parsed.name.clone(),
        version: parsed.version.clone(),
        is_app: false,
        features: parsed.features.clone(),
        root_caps: parsed.cargo_caps,
        ports,
        ..Default::default()
    };

    lower_types_pass(parsed, &gen_reg, &mut ctx, &mut proj);
    lower_fns_and_impls_pass(parsed, &gen_reg, &mock_fields, &mut ctx, &mut proj);
    ctx.flush_synthesized_types(&mut proj);
    proj.is_app = proj.funcs.iter().any(|f| f.name == "main" && !f.is_test);
    if !proj.ffi_fns.is_empty() {
        proj.root_caps.ffi = true;
    }
    proj
}

fn collect_aliases_and_consts(parsed: &ParsedRustCrate, ctx: &mut LowerCtx) {
    let empty = BTreeMap::new();
    for m in &parsed.modules {
        for item in &m.items {
            if let syn::Item::Type(ta) = item {
                ctx.type_aliases.insert(ta.ident.to_string(), (*ta.ty).clone());
            }
        }
    }
    for m in &parsed.modules {
        for item in &m.items {
            if let syn::Item::Const(c) = item {
                let hty = lower_type(&c.ty, ctx, &empty).helo;
                let mut sc = FnScope::default();
                let val = lower_expr(&c.expr, Some(&hty), ctx, &mut sc);
                ctx.consts.insert(c.ident.to_string(), (hty, val));
            }
        }
    }
}

fn lower_types_pass(
    parsed: &ParsedRustCrate,
    gen_reg: &generics::GenericRegistry,
    ctx: &mut LowerCtx,
    proj: &mut MigProject,
) {
    let empty = BTreeMap::new();
    for m in &parsed.modules {
        for item in &m.items {
            match item {
                syn::Item::Struct(s) => {
                    if m.is_test_mod && has_mock_prefix(&s.ident.to_string()) { continue; }
                    if has_non_trait_type_param(&s.generics, ctx) {
                        emit_monomorphized_structs(&m.stem, s, gen_reg, ctx, proj);
                    } else if let Some(ms) = lower_struct_decl(&m.stem, s, &empty, None, ctx) {
                        proj.structs.push(ms);
                    }
                }
                syn::Item::Enum(e) => {
                    proj.enums.push(lower_enum_decl(&m.stem, e, ctx));
                }
                _ => {}
            }
        }
    }
}

fn emit_monomorphized_structs(
    stem: &str, s: &syn::ItemStruct, gen_reg: &generics::GenericRegistry,
    ctx: &mut LowerCtx, proj: &mut MigProject,
) {
    let sname = s.ident.to_string();
    let Some(tparam) = first_type_param_name(&s.generics) else { return };
    let Some(insts) = gen_reg.struct_insts.get(&sname) else { return };
    for concrete in insts {
        let mut bind = BTreeMap::new();
        bind.insert(tparam.clone(), concrete.clone());
        let mono_name = format!("{}_{}", sname, sanitize_type_ident(concrete));
        if let Some(ms) = lower_struct_decl(stem, s, &bind, Some(mono_name), ctx) {
            proj.structs.push(ms);
        }
    }
}

fn lower_fns_and_impls_pass(
    parsed: &ParsedRustCrate,
    gen_reg: &generics::GenericRegistry,
    mock_fields: &BTreeMap<String, Vec<crate::model::MigField>>,
    ctx: &mut LowerCtx,
    proj: &mut MigProject,
) {
    let empty = BTreeMap::new();
    for m in &parsed.modules {
        for item in &m.items {
            match item {
                syn::Item::Fn(f) => {
                    let fname = f.sig.ident.to_string();
                    if ctx.fn_tier.get(&fname) == Some(&MigrationTier::TierCFfiBridge) {
                        proj.ffi_fns.push(extract_ffi_bridge_fn(f, ctx));
                        continue;
                    }
                    let vis_pub = matches!(f.vis, syn::Visibility::Public(_));
                    if has_non_trait_type_param(&f.sig.generics, ctx) {
                        emit_monomorphized_fns(m, f, vis_pub, gen_reg, ctx, proj);
                    } else {
                        let orig = FnOrigin { stem: &m.stem, is_test_mod: m.is_test_mod, owner: None, impl_port: None, vis_pub };
                        proj.funcs.push(lower_fn_item(orig, &f.attrs, &f.sig, &f.block, &empty, ctx));
                    }
                }
                syn::Item::Impl(imp) => lower_impl_block(m, imp, mock_fields, ctx, proj),
                _ => {}
            }
        }
    }
}

fn emit_monomorphized_fns(
    m: &crate::audit::ParsedModule, f: &syn::ItemFn, vis_pub: bool,
    gen_reg: &generics::GenericRegistry, ctx: &mut LowerCtx, proj: &mut MigProject,
) {
    let fname = f.sig.ident.to_string();
    let Some(tparam) = first_type_param_name(&f.sig.generics) else { return };
    let Some(insts) = gen_reg.fn_insts.get(&fname) else { return };
    for concrete in insts {
        let mut bind = BTreeMap::new();
        bind.insert(tparam.clone(), concrete.clone());
        let orig = FnOrigin { stem: &m.stem, is_test_mod: m.is_test_mod, owner: None, impl_port: None, vis_pub };
        let mut mf = lower_fn_item(orig, &f.attrs, &f.sig, &f.block, &bind, ctx);
        mf.name = mono_fn_name(&fname, concrete);
        proj.funcs.push(mf);
    }
}

fn first_type_param_name(g: &syn::Generics) -> Option<String> {
    for p in &g.params {
        if let syn::GenericParam::Type(tp) = p { return Some(tp.ident.to_string()); }
    }
    None
}
