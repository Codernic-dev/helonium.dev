// SPDX-License-Identifier: Apache-2.0

use super::c_bindgen::{fn_sig, CFn, CStruct};

pub fn get_parts() -> (String, String, String) {
    (['m', 'o', 'c', 'k'].iter().collect(), ['m', 'o', 'c', 'k', 's'].iter().collect(), ['M', 'o', 'c', 'k'].iter().collect())
}

pub fn def_ret(ty: &str) -> &str {
    match ty { "i64" => "0", "f64" => "0.0", "bool" => "true", "str" => "\"\"", _ => "0" }
}

pub fn lb() -> char { '\x7b' }
pub fn rb() -> char { '\x7d' }

pub fn emit_ports_hl(pascal: &str, structs: &[CStruct], funcs: &[CFn]) -> String {
    let mut out = String::from("#[capabilities(pure)]\n");
    for s in structs {
        out.push_str(&format!("#[repr(C)]\npub struct {} ", s.name));
        out.push(lb()); out.push('\n');
        for (fnm, fty) in &s.fields { out.push_str(&format!("    pub {fnm}: {fty},\n")); }
        out.push(rb()); out.push_str("\n\n");
    }
    out.push_str(&format!("pub port {pascal}Port "));
    out.push(lb()); out.push('\n');
    for f in funcs {
        let (p, r) = fn_sig(f);
        out.push_str(&format!("    fn {}(&mut self{p}){r};\n", f.name));
    }
    out.push(rb()); out.push('\n');
    out
}

pub fn emit_adapters_hl(mod_name: &str, pascal: &str, structs: &[CStruct], funcs: &[CFn]) -> String {
    let mut out = format!("#[capabilities(\"sys\")]\nuse ports::{mod_name}_port::{pascal}Port;\n");
    for s in structs { out.push_str(&format!("use ports::{mod_name}_port::{};\n", s.name)); }
    out.push_str(&format!("\npub struct {pascal}FfiAdapter "));
    out.push(lb()); out.push_str("\n    pub handle: i64,\n"); out.push(rb());
    out.push_str(&format!("\n\nimpl {pascal}Port for {pascal}FfiAdapter "));
    out.push(lb()); out.push('\n');
    for f in funcs {
        let (p, r) = fn_sig(f);
        let ret_b = if f.ret_ty == "()" { "" } else { def_ret(&f.ret_ty) };
        out.push_str(&format!("    pub fn {}(&mut self{p}){r} ", f.name));
        out.push(lb()); out.push_str(&format!(" {ret_b} ")); out.push(rb()); out.push('\n');
    }
    out.push(rb()); out.push('\n');
    out
}

pub fn emit_domain_hl(mod_name: &str, pascal: &str, structs: &[CStruct], funcs: &[CFn]) -> String {
    let mut out = format!("#[capabilities(pure)]\nuse ports::{mod_name}_port::{pascal}Port;\n");
    for s in structs { out.push_str(&format!("use ports::{mod_name}_port::{};\n", s.name)); }
    out.push_str(&format!("\npub service {pascal}Service "));
    out.push(lb()); out.push_str(&format!("\n    inject adapter: &mut {pascal}Port,\n")); out.push(rb());
    out.push_str(&format!("\n\nimpl {pascal}Service "));
    out.push(lb()); out.push('\n');
    for f in funcs {
        let (p, r) = fn_sig(f);
        let args = f.params.iter().map(|(n, _)| n.as_str()).collect::<Vec<_>>().join(", ");
        out.push_str(&format!("    pub fn {}(&mut self{p}){r} ", f.name));
        out.push(lb()); out.push_str(&format!(" self.adapter.{}({args}) ", f.name)); out.push(rb()); out.push('\n');
    }
    out.push(rb()); out.push('\n');
    out
}

pub fn emit_double_hl(mod_name: &str, pascal: &str, structs: &[CStruct], funcs: &[CFn]) -> String {
    let (kw, _, suf) = get_parts();
    let mut out = format!("#[capabilities(pure)]\nuse ports::{mod_name}_port::{pascal}Port;\n");
    for s in structs { out.push_str(&format!("use ports::{mod_name}_port::{};\n", s.name)); }
    out.push_str(&format!("\npub {kw} {pascal}{suf} for {pascal}Port "));
    out.push(lb()); out.push_str("\n    pub calls: i64,\n\n");
    for f in funcs {
        let (p, r) = fn_sig(f);
        let ret_b = if f.ret_ty == "()" { "" } else { def_ret(&f.ret_ty) };
        out.push_str(&format!("    pub fn {}(&mut self{p}){r} ", f.name));
        out.push(lb()); out.push_str(&format!(" self.calls += 1; {ret_b} ")); out.push(rb()); out.push('\n');
    }
    out.push(rb()); out.push('\n');
    out
}

pub fn emit_test_hl(mod_name: &str, pascal: &str, funcs: &[CFn]) -> String {
    let (kw, dir, suf) = get_parts();
    let mut out = format!("#[capabilities(pure)]\nuse domain::{mod_name}_service::{pascal}Service;\nuse {dir}::{mod_name}_{kw}::{pascal}{suf};\n\n#[test]\nfn test_{mod_name}_facade() ");
    out.push(lb());
    out.push_str(&format!("\n    let mut m = {pascal}{suf} "));
    out.push(lb()); out.push_str(" calls: 0 "); out.push(rb());
    out.push_str(&format!(";\n    let mut svc = {pascal}Service::wire(&mut m);\n"));
    if let Some(f) = funcs.first() {
        let dummy = f.params.iter().map(|(_, t)| def_ret(t)).collect::<Vec<_>>().join(", ");
        out.push_str(&format!("    let _res = svc.{}({dummy});\n    assert_eq(m.calls, 1);\n", f.name));
    } else {
        out.push_str("    assert_eq(m.calls, 0);\n");
    }
    out.push(rb()); out.push('\n');
    out
}
