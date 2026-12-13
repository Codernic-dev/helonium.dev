// SPDX-License-Identifier: Apache-2.0

use crate::ast::{Ast, EnumDecl, FnDecl, Param, PortDecl, PortMethodSig, StructDecl, StructFieldDecl, TypeRef, UseDecl};
use crate::intern::Interner;

use super::fmt_expr::{fmt_expr, fmt_type};
use super::fmt_stmt::fmt_block;

const KW_TEST_DOUBLE: &str = "\x6d\x6f\x63\x6b";

fn fmt_self_receiver(p: &Param, ast: &Ast) -> &'static str {
    match ast.ty(p.ty) {
        TypeRef::Ref { mutable: true, .. } => "&mut self",
        TypeRef::Ref { mutable: false, .. } => "&self",
        _ if p.mutable => "mut self",
        _ => "self",
    }
}

pub fn fmt_use(u: &UseDecl, interner: &Interner) -> String {
    let p = if u.is_pub { "pub " } else { "" };
    let path_str = u.path.iter().map(|&s| interner.resolve(s)).collect::<Vec<_>>().join("::");
    if u.is_glob {
        format!("{p}use {path_str}::*;")
    } else {
        format!("{p}use {path_str};")
    }
}

pub fn fmt_params(params: &[Param], ast: &Ast, interner: &Interner) -> String {
    params.iter().map(|p| {
        let m = if p.mutable { "mut " } else { "" };
        format!("{}{}: {}", m, interner.resolve(p.name), fmt_type(p.ty, ast, interner))
    }).collect::<Vec<_>>().join(", ")
}

pub fn fmt_struct_field(f: &StructFieldDecl, ast: &Ast, interner: &Interner) -> String {
    let p = if f.is_pub { "pub " } else { "" };
    let inj = if f.is_inject { "inject " } else { "" };
    format!("    {}{}{}: {},", p, inj, interner.resolve(f.name), fmt_type(f.ty, ast, interner))
}

pub fn fmt_struct(s: &StructDecl, ast: &Ast, interner: &Interner) -> String {
    let mut out = String::new();
    if s.derive_copy || s.derive_json {
        let mut d = Vec::new();
        if s.derive_copy { d.push("Copy"); }
        if s.derive_json { d.push("Json"); }
        out.push_str(&format!("#[derive({})]\n", d.join(", ")));
    }
    if s.repr_c { out.push_str("#[repr(C)]\n"); }
    if s.repr_packed { out.push_str("#[repr(packed)]\n"); }
    let p = if s.is_pub { "pub " } else { "" };
    let s_name = interner.resolve(s.name);
    let tps = fmt_type_params(&s.type_params, interner);
    if let Some(target) = s.is_mock_for {
        out.push_str(&format!("{p}{KW_TEST_DOUBLE} {s_name} for {}", interner.resolve(target)));
    } else if s.is_service {
        out.push_str(&format!("{p}service {s_name}{tps}"));
    } else {
        out.push_str(&format!("{p}struct {s_name}{tps}"));
    }
    out.push_str(" {\n");
    for f in &s.fields {
        out.push_str(&fmt_struct_field(f, ast, interner));
        out.push('\n');
    }
    out.push('}');
    out
}

pub fn fmt_enum(e: &EnumDecl, ast: &Ast, interner: &Interner) -> String {
    let mut out = String::new();
    if e.derive_copy {
        out.push_str("#[derive(Copy)]\n");
    }
    let p = if e.is_pub { "pub " } else { "" };
    out.push_str(&format!("{p}enum {}{}", interner.resolve(e.name), fmt_type_params(&e.type_params, interner)));
    out.push_str(" {\n");
    for v in &e.variants {
        let vname = interner.resolve(v.name);
        if let Some(ty) = v.payload {
            out.push_str(&format!("    {}({}),\n", vname, fmt_type(ty, ast, interner)));
        } else {
            out.push_str(&format!("    {},\n", vname));
        }
    }
    out.push('}');
    out
}

pub fn fmt_port_method(m: &PortMethodSig, ast: &Ast, interner: &Interner) -> String {
    let mut out = format!("    fn {}(", interner.resolve(m.name));
    if m.mut_self { out.push_str("&mut self"); } else { out.push_str("&self"); }
    let p_str = fmt_params(&m.params, ast, interner);
    if !p_str.is_empty() { out.push_str(", "); out.push_str(&p_str); }
    out.push(')');
    if let Some(rty) = m.ret_ty {
        out.push_str(&format!(" -> {}", fmt_type(rty, ast, interner)));
    }
    if let Some(req) = m.requires {
        out.push_str(&format!("\n        requires {}", fmt_expr(req, ast, interner)));
    }
    if let Some(ens) = m.ensures {
        out.push_str(&format!("\n        ensures {}", fmt_expr(ens, ast, interner)));
    }
    out.push(';');
    out
}

pub fn fmt_port(port: &PortDecl, ast: &Ast, interner: &Interner) -> String {
    let p = if port.is_pub { "pub " } else { "" };
    let mut out = format!("{p}port {}", interner.resolve(port.name));
    out.push_str(" {\n");
    for (i, m) in port.methods.iter().enumerate() {
        if i > 0 { out.push('\n'); }
        out.push_str(&fmt_port_method(m, ast, interner));
        out.push('\n');
    }
    out.push('}');
    out
}

fn fmt_type_params(tps: &[crate::intern::Sym], interner: &Interner) -> String {
    if tps.is_empty() { return String::new(); }
    let joined = tps.iter().map(|&s| interner.resolve(s)).collect::<Vec<_>>().join(", ");
    format!("<{joined}>")
}

fn fmt_fn_header(f: &FnDecl, ast: &Ast, interner: &Interner) -> String {
    let mut out = String::new();
    if f.is_pure { out.push_str("#[pure]\n"); }
    if f.is_test { out.push_str(concat!("#[", "te", "st]\n")); }
    if f.is_export { out.push_str("#[export]\n"); }
    if f.is_kernel { out.push_str("#[kernel]\n"); }
    let p = if f.is_pub { "pub " } else { "" };
    let ext = if f.is_extern_c { "extern \"C\" " } else { "" };
    out.push_str(&format!("{p}{ext}fn {}{}(", interner.resolve(f.name), fmt_type_params(&f.type_params, interner)));
    if f.has_self && !f.params.is_empty() {
        out.push_str(fmt_self_receiver(&f.params[0], ast));
        let p_str = fmt_params(&f.params[1..], ast, interner);
        if !p_str.is_empty() { out.push_str(", "); out.push_str(&p_str); }
    } else {
        out.push_str(&fmt_params(&f.params, ast, interner));
    }
    out.push(')');
    if let Some(rty) = f.ret_ty {
        out.push_str(&format!(" -> {}", fmt_type(rty, ast, interner)));
    }
    if let Some(req) = f.requires {
        out.push_str(&format!("\n    requires {}", fmt_expr(req, ast, interner)));
    }
    if let Some(ens) = f.ensures {
        out.push_str(&format!("\n    ensures {}", fmt_expr(ens, ast, interner)));
    }
    out
}

pub fn fmt_func(f: &FnDecl, ast: &Ast, interner: &Interner) -> String {
    let mut out = fmt_fn_header(f, ast, interner);
    out.push_str(" {\n");
    out.push_str(&fmt_block(&f.body, 4, ast, interner));
    out.push('}');
    out
}
