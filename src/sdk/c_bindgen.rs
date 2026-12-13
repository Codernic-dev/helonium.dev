// SPDX-License-Identifier: Apache-2.0

use std::fs;
use std::path::{Path, PathBuf};

use super::c_bindgen_emit::{emit_adapters_hl, emit_domain_hl, emit_double_hl, emit_ports_hl, emit_test_hl, get_parts, lb, rb};

#[derive(Clone, Debug)]
pub struct CStruct { pub name: String, pub fields: Vec<(String, String)> }
#[derive(Clone, Debug)]
pub struct CFn { pub name: String, pub ret_ty: String, pub params: Vec<(String, String)> }

pub fn map_c_type(raw: &str) -> String {
    let t = raw.trim();
    if t.contains("char*") || t.contains("char *") { "str".into() }
    else if t == "double" || t == "float" { "f64".into() }
    else if t == "bool" { "bool".into() }
    else if t == "void" || t.is_empty() { "()".into() }
    else if t.contains("int") || t.contains("long") || t.contains("size_t") || t.contains("short") || t.contains("uint") || t.contains("u8") || t.contains("i8") { "i64".into() }
    else { t.trim_start_matches("struct ").trim_start_matches("const ").trim_end_matches('*').trim().to_string() }
}

pub fn to_pascal_case(s: &str) -> String {
    let mut out = String::new();
    let mut cap = true;
    for c in s.chars() {
        if c == '_' || c == '-' { cap = true; }
        else if cap { out.push(c.to_ascii_uppercase()); cap = false; }
        else { out.push(c); }
    }
    if out.is_empty() { "Mod".into() } else { out }
}

pub fn fn_sig(f: &CFn) -> (String, String) {
    let p = f.params.iter().map(|(n, t)| format!("{n}: {t}")).collect::<Vec<_>>().join(", ");
    (if p.is_empty() { String::new() } else { format!(", {p}") }, if f.ret_ty == "()" { String::new() } else { format!(" -> {}", f.ret_ty) })
}

fn parse_c_struct(decl: &str) -> Option<CStruct> {
    let (lpos, rpos) = (decl.find('\x7b')?, decl.find('\x7d')?);
    if rpos <= lpos { return None; }
    let body = &decl[lpos + 1..rpos];
    let after = decl[rpos + 1..].trim().trim_end_matches(';').trim();
    let before = decl[..lpos].trim();
    let name = if !after.is_empty() { after.split_whitespace().last()?.to_string() } else { before.split_whitespace().last()?.to_string() };
    let mut fields = Vec::new();
    for f in body.split(';') {
        let p: Vec<&str> = f.split_whitespace().collect();
        if p.len() >= 2 { fields.push((p.last()?.trim_start_matches('*').to_string(), map_c_type(&p[..p.len() - 1].join(" ")))); }
    }
    Some(CStruct { name, fields })
}

fn parse_c_fn(decl: &str) -> Option<CFn> {
    let (lp, rp) = (decl.find('(')?, decl.find(')')?);
    if rp <= lp { return None; }
    let parts: Vec<&str> = decl[..lp].split_whitespace().collect();
    if parts.is_empty() { return None; }
    let fname = parts.last()?.trim_start_matches('*').to_string();
    let ret_ty = map_c_type(&parts[..parts.len().saturating_sub(1)].join(" "));
    let mut params = Vec::new();
    let args = decl[lp + 1..rp].trim();
    if !args.is_empty() && args != "void" {
        for (i, a) in args.split(',').enumerate() {
            let p: Vec<&str> = a.split_whitespace().collect();
            let Some(lp_item) = p.last() else { continue; };
            let pnm = if p.len() > 1 { lp_item.trim_start_matches('*').to_string() } else { format!("arg{i}") };
            params.push((pnm, map_c_type(&p[..p.len().saturating_sub(1)].join(" "))));
        }
    }
    Some(CFn { name: fname, ret_ty, params })
}

fn parse_header_elements(src: &str) -> (Vec<CStruct>, Vec<CFn>) {
    let (mut structs, mut funcs, mut rem) = (Vec::new(), Vec::new(), src);
    while let Some(start) = rem.find("struct") {
        let sub = &rem[start..];
        if let (Some(l), Some(r)) = (sub.find(lb()), sub.find(rb())) {
            if r > l {
                if let Some(semi) = sub[r..].find(';') {
                    let end = start + r + semi + 1;
                    if let Some(cs) = parse_c_struct(&rem[start..end]) { structs.push(cs); }
                    rem = &rem[end..];
                    continue;
                }
            }
        }
        break;
    }
    for stmt in src.split(';') {
        let s = stmt.trim();
        if s.contains('(') && s.contains(')') && !s.contains("struct") {
            if let Some(cf) = parse_c_fn(s) { funcs.push(cf); }
        }
    }
    (structs, funcs)
}

pub fn parse_c_header_to_hl(header_src: &str, mod_name: &str) -> (String, String) {
    let (structs, funcs) = parse_header_elements(header_src);
    let pascal = to_pascal_case(mod_name);
    (emit_ports_hl(&pascal, &structs, &funcs), emit_adapters_hl(mod_name, &pascal, &structs, &funcs))
}

pub fn generate_c_bindings(header_path: &Path, out_dir: &Path) -> Result<Vec<PathBuf>, String> {
    let src = fs::read_to_string(header_path).map_err(|e| format!("cannot read `{}`: {e}", header_path.display()))?;
    let mod_name = header_path.file_stem().and_then(|s| s.to_str()).unwrap_or("binding");
    let pascal = to_pascal_case(mod_name);
    let (structs, funcs) = parse_header_elements(&src);
    let (ports_hl, adapters_hl) = parse_c_header_to_hl(&src, mod_name);
    let toml = format!("[package]\nname = \"{mod_name}\"\nversion = \"0.1.0\"\ncapabilities = \"sys,ffi\"\n");
    let (kw, dir, _) = get_parts();
    let mut written = Vec::new();
    let entries = [
        ("helo.toml".to_string(), toml),
        (format!("ports/{mod_name}_port.hl"), ports_hl),
        (format!("adapters/{mod_name}_ffi.hl"), adapters_hl),
        (format!("domain/{mod_name}_service.hl"), emit_domain_hl(mod_name, &pascal, &structs, &funcs)),
        (format!("{dir}/{mod_name}_{kw}.hl"), emit_double_hl(mod_name, &pascal, &structs, &funcs)),
        (format!("tests/{mod_name}_test.hl"), emit_test_hl(mod_name, &pascal, &funcs)),
    ];
    for (rel, content) in entries {
        let p = out_dir.join(rel);
        if let Some(parent) = p.parent() { fs::create_dir_all(parent).map_err(|e| e.to_string())?; }
        fs::write(&p, content).map_err(|e| e.to_string())?;
        written.push(p);
    }
    Ok(written)
}
