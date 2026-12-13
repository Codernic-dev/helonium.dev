// Copyright (c) Tadeop. All rights reserved.
// Canonicalizes `syn::Type` into Helonium native & runtime types.

use std::collections::BTreeMap;
use super::context::{sanitize_type_ident, LowerCtx};

#[derive(Clone, Debug)]
pub struct LoweredType {
    pub helo: String,
    pub is_unsigned: bool,
}

impl LoweredType {
    fn plain(s: impl Into<String>) -> Self {
        Self { helo: s.into(), is_unsigned: false }
    }
}

pub fn lower_type(
    ty: &syn::Type,
    ctx: &mut LowerCtx,
    generic_bindings: &BTreeMap<String, String>,
) -> LoweredType {
    match ty {
        syn::Type::Tuple(t) if t.elems.is_empty() => LoweredType::plain("()"),
        syn::Type::Reference(r) => lower_ref_type(r, ctx, generic_bindings),
        syn::Type::Slice(s) => lower_slice_type(&s.elem, false, ctx, generic_bindings),
        syn::Type::TraitObject(tobj) => lower_trait_bounds(tobj.bounds.iter(), false, ctx),
        syn::Type::ImplTrait(it) => lower_trait_bounds(it.bounds.iter(), false, ctx),
        syn::Type::Paren(p) => lower_type(&p.elem, ctx, generic_bindings),
        syn::Type::Group(g) => lower_type(&g.elem, ctx, generic_bindings),
        syn::Type::Path(tp) => lower_path_type(tp, ctx, generic_bindings),
        _ => LoweredType::plain("i64"),
    }
}

fn lower_ref_type(
    r: &syn::TypeReference, ctx: &mut LowerCtx, generic_bindings: &BTreeMap<String, String>,
) -> LoweredType {
    let is_mut = r.mutability.is_some();
    if let syn::Type::Slice(s) = &*r.elem {
        return lower_slice_type(&s.elem, is_mut, ctx, generic_bindings);
    }
    if let syn::Type::TraitObject(tobj) = &*r.elem {
        return lower_trait_bounds(tobj.bounds.iter(), is_mut, ctx);
    }
    if let syn::Type::Path(tp) = &*r.elem {
        if let Some(seg) = tp.path.segments.last() {
            let id = seg.ident.to_string();
            if matches!(id.as_str(), "str" | "Path" | "OsStr") {
                return LoweredType::plain("str");
            }
            if let Some(port) = ctx.traits_to_ports.get(&id).cloned() {
                let pfx = if is_mut || ctx.port_needs_mut.get(&port).copied().unwrap_or(false) { "&mut " } else { "&" };
                return LoweredType::plain(format!("{}{}", pfx, port));
            }
        }
    }
    let inner = lower_type(&r.elem, ctx, generic_bindings);
    if (inner.helo == "str" && !is_mut) || inner.helo.starts_with('&') {
        return inner;
    }
    LoweredType::plain(format!("{}{}", if is_mut { "&mut " } else { "&" }, inner.helo))
}

fn lower_slice_type(
    elem: &syn::Type, is_mut: bool, ctx: &mut LowerCtx, generic_bindings: &BTreeMap<String, String>,
) -> LoweredType {
    if is_u8_type(elem) {
        return LoweredType::plain(if is_mut { "&mut Bytes" } else { "&Bytes" });
    }
    let inner = lower_type(elem, ctx, generic_bindings);
    let pfx = if is_mut { "&mut Vec<" } else { "&Vec<" };
    LoweredType::plain(format!("{}{}>", pfx, vec_elem_safe(&inner.helo)))
}

fn lower_trait_bounds<'a, I: Iterator<Item = &'a syn::TypeParamBound>>(
    bounds: I, is_mut: bool, ctx: &LowerCtx,
) -> LoweredType {
    for b in bounds {
        if let syn::TypeParamBound::Trait(tb) = b {
            if let Some(seg) = tb.path.segments.last() {
                let tname = seg.ident.to_string();
                let port = ctx.traits_to_ports.get(&tname).cloned().unwrap_or_else(|| format!("{}Port", tname));
                let pfx = if is_mut || ctx.port_needs_mut.get(&port).copied().unwrap_or(false) { "&mut " } else { "&" };
                return LoweredType::plain(format!("{}{}", pfx, port));
            }
        }
    }
    LoweredType::plain("i64")
}

fn lower_path_type(
    tp: &syn::TypePath, ctx: &mut LowerCtx, generic_bindings: &BTreeMap<String, String>,
) -> LoweredType {
    let Some(seg) = tp.path.segments.last() else { return LoweredType::plain("i64") };
    let ident = seg.ident.to_string();
    if let Some(bound_ty) = generic_bindings.get(&ident) {
        return LoweredType::plain(bound_ty.clone());
    }
    if let Some(alias_ty) = ctx.type_aliases.get(&ident).cloned() {
        return lower_type(&alias_ty, ctx, generic_bindings);
    }
    match ident.as_str() {
        "i8" | "i16" | "i32" | "i64" | "i128" | "isize" => LoweredType::plain("i64"),
        "u8" | "u16" | "u32" | "u64" | "u128" | "usize" => LoweredType { helo: "i64".into(), is_unsigned: true },
        "f32" | "f64" => LoweredType::plain("f64"),
        "bool" => LoweredType::plain("bool"),
        "char" | "str" | "String" | "PathBuf" | "OsString" => LoweredType::plain("str"),
        "Bytes" | "BytesMut" => LoweredType::plain("Bytes"),
        "SecretString" | "Secret" => LoweredType::plain("Secret<str>"),
        "Connection" | "SqliteConnection" | "SqlitePool" | "Db" => LoweredType::plain("Db"),
        "Value" | "Json" => LoweredType::plain("Json"),
        "TcpListener" | "Server" => LoweredType::plain("Server"),
        "Box" | "Arc" | "Rc" | "Cow" => first_generic_type(seg)
            .map(|t| lower_type(t, ctx, generic_bindings))
            .unwrap_or_else(|| LoweredType::plain("str")),
        "Vec" => lower_vec_generic(seg, ctx, generic_bindings),
        "Sender" | "Receiver" | "Channel" => {
            let el = first_generic_helo(seg, ctx, generic_bindings).unwrap_or_else(|| "i64".into());
            LoweredType::plain(format!("Channel<{}>", vec_elem_safe(&el)))
        }
        "JoinHandle" | "Task" => {
            let el = first_generic_helo(seg, ctx, generic_bindings).unwrap_or_else(|| "i64".into());
            let ok = if matches!(el.as_str(), "i64" | "f64" | "bool" | "str" | "()") { el } else { "str".into() };
            LoweredType::plain(format!("Task<{}>", ok))
        }
        "Option" => {
            let inner = first_generic_helo(seg, ctx, generic_bindings).unwrap_or_else(|| "i64".into());
            LoweredType::plain(ctx.register_option(&inner))
        }
        "Result" => {
            let ok = first_generic_helo(seg, ctx, generic_bindings).unwrap_or_else(|| "i64".into());
            LoweredType::plain(ctx.register_result(&ok))
        }
        _ if ctx.service_layouts.contains_key(&ident) => LoweredType::plain(ident),
        _ => match first_generic_helo(seg, ctx, generic_bindings) {
            Some(arg) => LoweredType::plain(format!("{}_{}", ident, sanitize_type_ident(&arg))),
            None => LoweredType::plain(super::impls_ffi::sanitize_mock_ident(&ident)),
        },
    }
}

fn first_generic_type(seg: &syn::PathSegment) -> Option<&syn::Type> {
    if let syn::PathArguments::AngleBracketed(ab) = &seg.arguments {
        for arg in &ab.args {
            if let syn::GenericArgument::Type(t) = arg { return Some(t); }
        }
    }
    None
}

fn first_generic_helo(
    seg: &syn::PathSegment, ctx: &mut LowerCtx, generic_bindings: &BTreeMap<String, String>,
) -> Option<String> {
    first_generic_type(seg).map(|t| lower_type(t, ctx, generic_bindings).helo)
}

fn lower_vec_generic(
    seg: &syn::PathSegment, ctx: &mut LowerCtx, generic_bindings: &BTreeMap<String, String>,
) -> LoweredType {
    if let Some(inner_ty) = first_generic_type(seg) {
        if is_u8_type(inner_ty) { return LoweredType::plain("Bytes"); }
        let inner = lower_type(inner_ty, ctx, generic_bindings);
        return LoweredType::plain(format!("Vec<{}>", vec_elem_safe(&inner.helo)));
    }
    LoweredType::plain("Vec<i64>")
}

fn is_u8_type(ty: &syn::Type) -> bool {
    matches!(ty, syn::Type::Path(tp) if tp.path.segments.last().is_some_and(|s| s.ident == "u8"))
}

fn vec_elem_safe(helo: &str) -> &str {
    if matches!(helo, "i64" | "f64" | "bool" | "str") { helo } else { "str" }
}
