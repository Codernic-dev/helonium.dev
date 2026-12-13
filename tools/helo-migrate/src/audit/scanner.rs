// Copyright (c) Tadeop. All rights reserved.
// AST item auditor: computes line spans, Tier A/B/C classification, and direct I/O taint.

use std::collections::{BTreeMap, BTreeSet};
use syn::spanned::Spanned;
use syn::visit::{self, Visit};

use super::ParsedModule;
use crate::model::{CapabilityFlags, ItemAudit, MigrationTier};

#[derive(Default)]
pub struct CrateScanState {
    pub audits: Vec<ItemAudit>,
    pub fn_taint: BTreeMap<String, CapabilityFlags>,
    pub fn_calls: BTreeMap<String, BTreeSet<String>>,
    pub fn_tier: BTreeMap<String, MigrationTier>,
}

pub fn scan_module_items(module: &ParsedModule, state: &mut CrateScanState) {
    for item in &module.items {
        match item {
            syn::Item::Fn(f) => scan_fn_item(&module.display_path, None, &f.sig, &f.block, f.span(), state),
            syn::Item::Impl(imp) => scan_impl_block(&module.display_path, imp, state),
            syn::Item::Struct(s) => audit_type_decl(&module.display_path, "struct", &s.ident.to_string(), &s.generics, s.span(), state),
            syn::Item::Enum(e) => audit_enum_decl(&module.display_path, e, state),
            syn::Item::Trait(t) => audit_trait_decl(&module.display_path, t, state),
            _ => {}
        }
    }
}

fn span_lines(sp: proc_macro2::Span) -> usize {
    let s = sp.start().line;
    let e = sp.end().line;
    e.saturating_sub(s) + 1
}

fn scan_impl_block(file: &str, imp: &syn::ItemImpl, state: &mut CrateScanState) {
    let target = quote::ToTokens::to_token_stream(&imp.self_ty).to_string().replace(' ', "");
    for it in &imp.items {
        if let syn::ImplItem::Fn(m) = it {
            scan_fn_item(file, Some(&target), &m.sig, &m.block, m.span(), state);
        }
    }
}

fn audit_type_decl(
    file: &str, kind: &str, name: &str, generics: &syn::Generics, sp: proc_macro2::Span, state: &mut CrateScanState,
) {
    let mut notes = Vec::new();
    let tier = if generics.params.is_empty() {
        MigrationTier::TierADirect
    } else {
        notes.push("generic parameters monomorphized or lifetime-erased".into());
        MigrationTier::TierBAutoRewrite
    };
    state.audits.push(ItemAudit {
        file: file.into(), kind: kind.into(), name: name.into(),
        lines: span_lines(sp), tier, capabilities: Vec::new(), notes,
    });
}

fn audit_enum_decl(file: &str, e: &syn::ItemEnum, state: &mut CrateScanState) {
    let mut notes = Vec::new();
    let multi = e.variants.iter().any(|v| v.fields.len() > 1 || matches!(v.fields, syn::Fields::Named(_)));
    if multi { notes.push("multi-field variants lowered to synthesized payload structs".into()); }
    if !e.generics.params.is_empty() { notes.push("generic enum monomorphized".into()); }
    let tier = if notes.is_empty() { MigrationTier::TierADirect } else { MigrationTier::TierBAutoRewrite };
    state.audits.push(ItemAudit {
        file: file.into(), kind: "enum".into(), name: e.ident.to_string(),
        lines: span_lines(e.span()), tier, capabilities: Vec::new(), notes,
    });
}

fn audit_trait_decl(file: &str, t: &syn::ItemTrait, state: &mut CrateScanState) {
    state.audits.push(ItemAudit {
        file: file.into(), kind: "trait".into(), name: t.ident.to_string(),
        lines: span_lines(t.span()), tier: MigrationTier::TierBAutoRewrite,
        capabilities: Vec::new(), notes: vec!["remodeled into abstract Helonium `port` contract".into()],
    });
}

fn scan_fn_item(
    file: &str, owner: Option<&str>, sig: &syn::Signature, block: &syn::Block,
    sp: proc_macro2::Span, state: &mut CrateScanState,
) {
    let qname = match owner {
        Some(o) => format!("{}::{}", o, sig.ident),
        None => sig.ident.to_string(),
    };
    let mut v = FnVisitor::default();
    if sig.unsafety.is_some() { v.has_unsafe = true; }
    if !sig.generics.params.is_empty() { v.rewrites.insert("generics/lifetimes"); }
    v.scan_sig(sig);
    v.visit_block(block);

    let lines = span_lines(sp);
    if lines > 40 { v.rewrites.insert("pirsig_fn_slicer(>40L)"); }
    let tier = if v.has_unsafe || v.has_raw_ptr {
        v.caps.ffi = true;
        MigrationTier::TierCFfiBridge
    } else if !v.rewrites.is_empty() {
        MigrationTier::TierBAutoRewrite
    } else {
        MigrationTier::TierADirect
    };
    let mut notes: Vec<String> = v.rewrites.into_iter().map(str::to_string).collect();
    if tier == MigrationTier::TierCFfiBridge {
        notes.push("unsafe/raw-pointer isolated behind C-ABI FFI bridge".into());
    }
    state.fn_taint.insert(qname.clone(), v.caps);
    state.fn_calls.insert(qname.clone(), v.callees);
    state.fn_tier.insert(qname.clone(), tier);
    state.audits.push(ItemAudit {
        file: file.into(), kind: "fn".into(), name: qname,
        lines, tier, capabilities: v.caps.names(), notes,
    });
}

#[derive(Default)]
struct FnVisitor {
    has_unsafe: bool,
    has_raw_ptr: bool,
    rewrites: BTreeSet<&'static str>,
    caps: CapabilityFlags,
    callees: BTreeSet<String>,
}

impl FnVisitor {
    fn scan_sig(&mut self, sig: &syn::Signature) {
        let s = quote::ToTokens::to_token_stream(sig).to_string();
        if s.contains("* const") || s.contains("* mut") { self.has_raw_ptr = true; }
        for u in ["u8", "u16", "u32", "u64", "usize"] {
            if s.split(|c: char| !c.is_alphanumeric() && c != '_').any(|t| t == u) {
                self.rewrites.insert("unsigned_to_i64_contract");
            }
        }
        if s.contains("Option") || s.contains("Result") || s.contains("String") {
            self.rewrites.insert("stdlib_type_canonicalization");
        }
    }
}

impl<'ast> Visit<'ast> for FnVisitor {
    fn visit_expr(&mut self, e: &'ast syn::Expr) {
        match e {
            syn::Expr::Unsafe(_) => self.has_unsafe = true,
            syn::Expr::ForLoop(_) => { self.rewrites.insert("for_to_while"); }
            syn::Expr::Try(_) => { self.rewrites.insert("try_operator_match"); }
            syn::Expr::Closure(_) => { self.rewrites.insert("closure_desugar"); }
            syn::Expr::Macro(m) => {
                let mname = m.mac.path.segments.last().map(|s| s.ident.to_string()).unwrap_or_default();
                if mname == "asm" { self.has_unsafe = true; }
                else { self.rewrites.insert("macro_to_intrinsic"); }
            }
            syn::Expr::Call(c) => super::taint::record_call_expr(c, &mut self.caps, &mut self.callees),
            syn::Expr::MethodCall(mc) => super::taint::record_method_taint(mc, &mut self.caps, &mut self.rewrites, &mut self.callees),
            _ => {}
        }
        visit::visit_expr(self, e);
    }

    fn visit_type(&mut self, ty: &'ast syn::Type) {
        if matches!(ty, syn::Type::Ptr(_)) { self.has_raw_ptr = true; }
        visit::visit_type(self, ty);
    }
}
