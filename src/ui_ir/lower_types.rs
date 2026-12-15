// SPDX-License-Identifier: Apache-2.0

use std::path::Path;

use crate::ast::{BinOp, Expr, ExprId, ModId, TypeRef, TypeRefId};
use crate::loader::ui_roles::extract_fsd_slice;
use crate::loader::LoadedProject;
use crate::span::FileRole;
use super::UiFieldIr;

pub fn extract_call_props(project: &LoadedProject, eid: ExprId) -> Vec<(String, String)> {
    if let Expr::StructInit { fields, .. } = project.ast.expr(eid) {
        return fields
            .iter()
            .map(|(k, ve, _)| (format!("prop:{}", project.interner.resolve(*k)), format_simple_expr(project, *ve)))
            .collect();
    }
    Vec::new()
}

pub fn format_simple_expr(project: &LoadedProject, eid: ExprId) -> String {
    match project.ast.expr(eid) {
        Expr::Str(s) => format!("\"{}\"", project.interner.resolve(*s)),
        Expr::Int(n) => n.to_string(),
        Expr::Bool(b) => b.to_string(),
        Expr::Var(s) => project.interner.resolve(*s).to_string(),
        Expr::Field { base, field } => {
            format!("{}.{}", format_simple_expr(project, *base), project.interner.resolve(*field))
        }
        Expr::PathCall { ns, member, has_parens, .. } => {
            let base = format!("{}::{}", project.interner.resolve(*ns), project.interner.resolve(*member));
            if *has_parens { format!("{base}()") } else { base }
        }
        Expr::MethodCall { receiver, method, .. } => {
            format!("{}.{}()", format_simple_expr(project, *receiver), project.interner.resolve(*method))
        }
        Expr::Binary { op, lhs, rhs } => {
            let s = match op {
                BinOp::Add => "+", BinOp::Sub => "-", BinOp::Mul => "*", BinOp::Div => "/",
                BinOp::Rem => "%", BinOp::BitAnd => "&", BinOp::BitOr => "|", BinOp::BitXor => "^",
                BinOp::Shl => "<<", BinOp::Shr => ">>", BinOp::Eq => "==", BinOp::Ne => "!=",
                BinOp::Lt => "<", BinOp::Le => "<=", BinOp::Gt => ">", BinOp::Ge => ">=",
                BinOp::And => "&&", BinOp::Or => "||",
            };
            format!("{} {s} {}", format_simple_expr(project, *lhs), format_simple_expr(project, *rhs))
        }
        _ => "true".to_string(),
    }
}

pub fn mod_fsd_location(project: &LoadedProject, mod_id: ModId) -> (String, String) {
    let Some(mf) = project.source_map.files.get(mod_id.0 as usize) else {
        return ("widgets".to_string(), String::new());
    };
    let layer = match mf.role {
        FileRole::UiShared => "shared",
        FileRole::UiEntity => "entities",
        FileRole::UiFeature => "features",
        FileRole::UiWidget => "widgets",
        FileRole::UiPage => "pages",
        FileRole::UiApp => "app",
        _ => "widgets",
    };
    let slice = extract_fsd_slice(Path::new(&mf.sf.name)).map(|x| x.1).unwrap_or_default();
    (layer.to_string(), slice)
}

pub fn extract_props(project: &LoadedProject, fdecl: &crate::ast::FnDecl) -> (Option<String>, Vec<UiFieldIr>) {
    let Some(p) = fdecl.params.first() else {
        return (None, Vec::new());
    };
    let props_ty = format_helo_ty(project, p.ty);
    let fields = project
        .ast
        .structs
        .iter()
        .find(|s| project.interner.resolve(s.name) == props_ty)
        .map(|s| struct_fields_ir(project, s))
        .unwrap_or_default();
    (Some(props_ty), fields)
}

pub fn struct_fields_ir(project: &LoadedProject, s: &crate::ast::StructDecl) -> Vec<UiFieldIr> {
    s.fields
        .iter()
        .map(|f| {
            let (helo_ty, ts_ty) = map_type_ref(project, f.ty);
            UiFieldIr { name: project.interner.resolve(f.name).to_string(), helo_ty, ts_ty }
        })
        .collect()
}

pub fn format_helo_ty(project: &LoadedProject, tid: TypeRefId) -> String {
    match project.ast.ty(tid) {
        TypeRef::Unit => "()".to_string(),
        TypeRef::Named(s) => project.interner.resolve(*s).to_string(),
        TypeRef::Generic { base, arg } => {
            format!("{}<{}>", project.interner.resolve(*base), format_helo_ty(project, *arg))
        }
        TypeRef::Generic2 { base, arg1, arg2 } => format!(
            "{}<{}, {}>",
            project.interner.resolve(*base),
            format_helo_ty(project, *arg1),
            format_helo_ty(project, *arg2)
        ),
        TypeRef::Ref { mutable, inner } => {
            format!("&{}{}", if *mutable { "mut " } else { "" }, format_helo_ty(project, *inner))
        }
        TypeRef::Slice(inner) => format!("&[{}]", format_helo_ty(project, *inner)),
        TypeRef::Fn { params, ret } => {
            let ps = params.iter().map(|&p| format_helo_ty(project, p)).collect::<Vec<_>>().join(", ");
            match ret { Some(r) => format!("Fn({ps}) -> {}", format_helo_ty(project, *r)), None => format!("Fn({ps})") }
        }
    }
}

pub fn map_type_ref(project: &LoadedProject, tid: TypeRefId) -> (String, String) {
    let helo_ty = format_helo_ty(project, tid);
    let ts_ty = match project.ast.ty(tid) {
        TypeRef::Unit => "void".to_string(),
        TypeRef::Named(s) => map_named_ts(project.interner.resolve(*s)),
        TypeRef::Generic { base, arg } => map_generic_ts(project, *base, *arg),
        TypeRef::Generic2 { base, arg1, arg2 } => format!(
            "{}<{}, {}>",
            project.interner.resolve(*base),
            map_type_ref(project, *arg1).1,
            map_type_ref(project, *arg2).1
        ),
        TypeRef::Ref { inner, .. } => map_type_ref(project, *inner).1,
        TypeRef::Slice(inner) => format!("readonly {}[]", map_type_ref(project, *inner).1),
        TypeRef::Fn { params, ret } => {
            let ps = params.iter().enumerate().map(|(i, &p)| format!("a{i}: {}", map_type_ref(project, p).1)).collect::<Vec<_>>().join(", ");
            let rt = ret.map(|r| map_type_ref(project, r).1).unwrap_or_else(|| "void".into());
            format!("({ps}) => {rt}")
        }
    };
    (helo_ty, ts_ty)
}

fn map_named_ts(name: &str) -> String {
    match name {
        "i8" | "u8" | "i16" | "u16" | "i32" | "u32" | "i64" | "u64" | "isize" | "usize"
        | "f32" | "f64" => "number".into(),
        "bool" => "boolean".into(),
        "str" => "string".into(),
        other if other.contains("__") => {
            let mut parts = other.split("__");
            let base = parts.next().unwrap_or(other);
            let args: Vec<String> = parts.map(map_named_ts).collect();
            if args.is_empty() { base.to_string() } else { format!("{base}<{}>", args.join(", ")) }
        }
        other => other.to_string(),
    }
}

fn map_generic_ts(project: &LoadedProject, base: crate::intern::Sym, arg: TypeRefId) -> String {
    let inner = map_type_ref(project, arg).1;
    match project.interner.resolve(base) {
        "Vec" => format!("readonly {inner}[]"),
        "Option" => format!("{inner} | undefined"),
        other => format!("{other}<{inner}>"),
    }
}

pub fn to_kebab_case(s: &str) -> String {
    let mut out = String::with_capacity(s.len() + 4);
    for (i, ch) in s.chars().enumerate() {
        if ch == '_' {
            out.push('-');
        } else if ch.is_ascii_uppercase() {
            if i > 0 && !out.ends_with('-') { out.push('-'); }
            out.push(ch.to_ascii_lowercase());
        } else {
            out.push(ch);
        }
    }
    out
}

pub fn snake_to_pascal(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    for part in s.split('_').filter(|p| !p.is_empty()) {
        let mut chars = part.chars();
        if let Some(first) = chars.next() {
            out.push(first.to_ascii_uppercase());
            out.push_str(chars.as_str());
        }
    }
    out
}
