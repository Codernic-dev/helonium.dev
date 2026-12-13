// SPDX-License-Identifier: Apache-2.0

use std::path::Path;
use crate::ast::{Ast, TypeRef, TypeRefId};
use crate::intern::Interner;
use crate::loader::{self, BuildMode};
use crate::sdk::symbols::write_canonical_expr;

pub fn to_kebab_case(s: &str) -> String {
    let mut out = String::with_capacity(s.len() + 4);
    for (i, c) in s.chars().enumerate() {
        if c.is_ascii_uppercase() {
            if i > 0 && !out.ends_with('-') { out.push('-'); }
            out.push(c.to_ascii_lowercase());
        } else if c == '_' {
            out.push('-');
        } else {
            out.push(c);
        }
    }
    out
}

pub fn format_wit_type(id: Option<TypeRefId>, ast: &Ast, interner: &Interner) -> String {
    let Some(id) = id else { return "()".into(); };
    if (id.0 as usize) >= ast.type_refs.len() { return "()".into(); }
    match &ast.type_refs[id.0 as usize] {
        TypeRef::Unit => "()".into(),
        TypeRef::Named(s) => match interner.resolve(*s) {
            "i8" => "s8".into(), "u8" => "u8".into(), "i32" => "s32".into(), "u32" => "u32".into(),
            "i64" => "s64".into(), "u64" => "u64".into(), "f32" => "f32".into(), "f64" => "f64".into(),
            "bool" => "bool".into(), "str" => "string".into(), "Bytes" => "list<u8>".into(), "Json" => "string".into(),
            other => to_kebab_case(other),
        },
        TypeRef::Generic { base, arg } => {
            let b = interner.resolve(*base);
            let inner = format_wit_type(Some(*arg), ast, interner);
            if b == "Vec" { format!("list<{inner}>") }
            else if b == "Option" { format!("option<{inner}>") }
            else { format!("{b}<{inner}>") }
        }
        TypeRef::Generic2 { base, arg1, arg2 } => {
            let b = interner.resolve(*base);
            let t1 = format_wit_type(Some(*arg1), ast, interner);
            let t2 = format_wit_type(Some(*arg2), ast, interner);
            if b == "Result" { format!("result<{t1}, {t2}>") }
            else { format!("{b}<{t1}, {t2}>") }
        }
        TypeRef::Ref { inner, .. } => format_wit_type(Some(*inner), ast, interner),
        TypeRef::Slice(inner) => format!("list<{}>", format_wit_type(Some(*inner), ast, interner)),
        TypeRef::Fn { .. } => "string".into(),
    }
}

fn emit_wit_records(ast: &Ast, interner: &Interner, out: &mut String) {
    for s in &ast.structs {
        if !s.is_pub || s.is_service { continue; }
        out.push_str("record ");
        out.push_str(&to_kebab_case(interner.resolve(s.name)));
        out.push_str(" {\n");
        for f in &s.fields {
            let ty = format_wit_type(Some(f.ty), ast, interner);
            out.push_str("    ");
            out.push_str(&to_kebab_case(interner.resolve(f.name)));
            out.push_str(": ");
            out.push_str(&ty);
            out.push_str(",\n");
        }
        out.push_str("}\n\n");
    }
}

fn emit_wit_variants(ast: &Ast, interner: &Interner, out: &mut String) {
    for e in &ast.enums {
        if !e.is_pub { continue; }
        let all_unit = e.variants.iter().all(|v| v.payload.is_none());
        out.push_str(if all_unit { "enum " } else { "variant " });
        out.push_str(&to_kebab_case(interner.resolve(e.name)));
        out.push_str(" {\n");
        for v in &e.variants {
            out.push_str("    ");
            out.push_str(&to_kebab_case(interner.resolve(v.name)));
            if let Some(p) = v.payload {
                out.push('(');
                out.push_str(&format_wit_type(Some(p), ast, interner));
                out.push(')');
            }
            out.push_str(",\n");
        }
        out.push_str("}\n\n");
    }
}

fn emit_method_signature(m: &crate::ast::PortMethodSig, ast: &Ast, interner: &Interner, out: &mut String) {
    if let Some(req) = m.requires {
        let mut c = String::new();
        write_canonical_expr(req, ast, interner, &mut c);
        out.push_str("    /// @requires: ");
        out.push_str(&c);
        out.push('\n');
    }
    if let Some(ens) = m.ensures {
        let mut c = String::new();
        write_canonical_expr(ens, ast, interner, &mut c);
        out.push_str("    /// @ensures: ");
        out.push_str(&c);
        out.push('\n');
    }
    let mut params = Vec::new();
    for param in &m.params {
        let p_ty = format_wit_type(Some(param.ty), ast, interner);
        params.push(format!("{}: {p_ty}", to_kebab_case(interner.resolve(param.name))));
    }
    let ret = format_wit_type(m.ret_ty, ast, interner);
    out.push_str(&format!("    {}: func({})", to_kebab_case(interner.resolve(m.name)), params.join(", ")));
    if ret != "()" { out.push_str(&format!(" -> {ret}")); }
    out.push_str(";\n");
}

fn emit_wit_interfaces(ast: &Ast, interner: &Interner, out: &mut String) {
    for p in &ast.ports {
        if !p.is_pub { continue; }
        out.push_str("interface ");
        out.push_str(&to_kebab_case(interner.resolve(p.name)));
        out.push_str(" {\n");
        for m in &p.methods {
            emit_method_signature(m, ast, interner, out);
        }
        out.push_str("}\n\n");
    }
}

fn emit_wit_world(pkg_name: &str, ast: &Ast, interner: &Interner, exports: &[usize], out: &mut String) {
    out.push_str("world ");
    out.push_str(&to_kebab_case(pkg_name));
    out.push_str(" {\n");
    for p in &ast.ports {
        if p.is_pub {
            out.push_str(&format!("    import {};\n", to_kebab_case(interner.resolve(p.name))));
        }
    }
    for &idx in exports {
        let f = &ast.funcs[idx];
        let mut params = Vec::new();
        for param in &f.params {
            let p_ty = format_wit_type(Some(param.ty), ast, interner);
            params.push(format!("{}: {p_ty}", to_kebab_case(interner.resolve(param.name))));
        }
        let ret = format_wit_type(f.ret_ty, ast, interner);
        out.push_str(&format!("    export {}: func({})", to_kebab_case(interner.resolve(f.name)), params.join(", ")));
        if ret != "()" { out.push_str(&format!(" -> {ret}")); }
        out.push_str(";\n");
    }
    out.push_str("}\n");
}

pub fn emit_wit_from_ast(pkg_name: &str, ast: &Ast, interner: &Interner, exports: &[usize]) -> String {
    let mut out = format!("package codernic:{}@0.8.0;\n\n", to_kebab_case(pkg_name));
    emit_wit_records(ast, interner, &mut out);
    emit_wit_variants(ast, interner, &mut out);
    emit_wit_interfaces(ast, interner, &mut out);
    emit_wit_world(pkg_name, ast, interner, exports, &mut out);
    out
}

pub fn generate_wit(project_path: &Path) -> Result<String, String> {
    let project = loader::load_project_from_path(project_path, BuildMode::Audit)
        .map_err(|(_, diags)| format!("failed to load project for WIT generation: {:?}", diags))?;
    let exports: Vec<usize> = project.ast.funcs.iter().enumerate()
        .filter(|(_, f)| f.is_export || (f.is_pub && f.impl_target.is_none() && f.impl_port.is_none() && !f.is_test))
        .map(|(idx, _)| idx).collect();
    Ok(emit_wit_from_ast(&project.project_name, &project.ast, &project.interner, &exports))
}
