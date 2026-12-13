// Copyright (c) Tadeop. All rights reserved.
// Renders `MigPort`, `MigStruct`, `MigEnum`, `MigFn`, `impl` blocks, and `MigMock` to `.hl` syntax.

use std::collections::BTreeMap;
use crate::model::*;

pub fn render_port(p: &MigPort) -> String {
    let mut out = format!("pub port {} {{\n", p.name);
    for m in &p.methods {
        let self_s = if m.mut_self { "&mut self" } else { "&self" };
        let mut args = vec![self_s.to_string()];
        for param in &m.params {
            args.push(format!("{}: {}", param.name, param.ty));
        }
        let ret = m.ret_ty.as_ref().map(|r| format!(" -> {}", r)).unwrap_or_default();
        let req = m.requires.as_ref().map(|c| format!(" requires {}", c)).unwrap_or_default();
        let ens = m.ensures.as_ref().map(|c| format!(" ensures {}", c)).unwrap_or_default();
        out.push_str(&format!("    fn {}({}){}{}{};\n", m.name, args.join(", "), ret, req, ens));
    }
    out.push_str("}\n");
    out
}

pub fn render_struct(s: &MigStruct) -> String {
    let mut out = String::new();
    let mut derives = Vec::new();
    if s.derive_copy { derives.push("Copy"); }
    if s.derive_json { derives.push("Json"); }
    if !derives.is_empty() {
        out.push_str(&format!("#[derive({})]\n", derives.join(", ")));
    }
    let vis = if s.is_pub { "pub " } else { "" };
    let kw = if s.is_service { "service" } else { "struct" };
    out.push_str(&format!("{}{} {} {{\n", vis, kw, s.name));
    for f in &s.fields {
        if f.is_inject {
            out.push_str(&format!("    inject {}: {},\n", f.name, f.ty));
        } else {
            let fvis = if f.is_pub { "pub " } else { "" };
            out.push_str(&format!("    {}{}: {},\n", fvis, f.name, f.ty));
        }
    }
    out.push_str("}\n");
    out
}

pub fn render_enum(e: &MigEnum) -> String {
    let mut out = String::new();
    if e.derive_copy { out.push_str("#[derive(Copy)]\n"); }
    let vis = if e.is_pub { "pub " } else { "" };
    out.push_str(&format!("{}enum {} {{\n", vis, e.name));
    for v in &e.variants {
        match &v.payload_ty {
            Some(pty) => out.push_str(&format!("    {}({}),\n", v.name, pty)),
            None => out.push_str(&format!("    {},\n", v.name)),
        }
    }
    out.push_str("}\n");
    out
}

pub fn render_fn(f: &MigFn, indent: &str) -> String {
    let mut out = String::new();
    if f.is_pure { out.push_str(&format!("{}#[pure]\n", indent)); }
    if f.is_test { out.push_str(&format!("{}#[test]\n", indent)); }
    if f.is_export { out.push_str(&format!("{}#[export]\n", indent)); }
    let vis = if f.is_pub && !f.is_test && f.name != "main" { "pub " } else { "" };
    let mut args = Vec::new();
    if let Some(is_mut) = f.self_mode {
        args.push(if is_mut { "&mut self".into() } else { "&self".into() });
    }
    for p in &f.params {
        let m = if p.mutable { "mut " } else { "" };
        args.push(format!("{}{}: {}", m, p.name, p.ty));
    }
    let ret = f.ret_ty.as_ref().map(|r| format!(" -> {}", r)).unwrap_or_default();
    let req = f.requires.as_ref().map(|c| format!(" requires {}", c)).unwrap_or_default();
    let ens = f.ensures.as_ref().map(|c| format!(" ensures {}", c)).unwrap_or_default();
    out.push_str(&format!("{}{}fn {}({}){}{}{} {{\n", indent, vis, f.name, args.join(", "), ret, req, ens));
    for line in &f.body_lines {
        for sub in line.lines() {
            out.push_str(&format!("{}    {}\n", indent, sub));
        }
    }
    out.push_str(&format!("{}}}\n", indent));
    out
}

pub fn render_grouped_impls(methods: &[&MigFn]) -> String {
    let mut groups: BTreeMap<(Option<String>, String), Vec<&MigFn>> = BTreeMap::new();
    for m in methods {
        if let Some(t) = &m.impl_target {
            groups.entry((m.impl_port.clone(), t.clone())).or_default().push(*m);
        }
    }
    let mut out = String::new();
    for ((port_opt, target), fns) in groups {
        match port_opt {
            Some(port) => out.push_str(&format!("impl {} for {} {{\n", port, target)),
            None => out.push_str(&format!("impl {} {{\n", target)),
        }
        for (idx, f) in fns.iter().enumerate() {
            if idx > 0 { out.push('\n'); }
            out.push_str(&render_fn(f, "    "));
        }
        out.push_str("}\n\n");
    }
    out
}

pub fn render_mock(m: &MigMock) -> String {
    let mut out = format!("pub mock {} for {} {{\n", m.name, m.port_name);
    for f in &m.fields {
        out.push_str(&format!("    pub {}: {},\n", f.name, f.ty));
    }
    if !m.fields.is_empty() && !m.methods.is_empty() {
        out.push('\n');
    }
    for (idx, method) in m.methods.iter().enumerate() {
        if idx > 0 { out.push('\n'); }
        out.push_str(&render_fn(method, "    "));
    }
    out.push_str("}\n");
    out
}
