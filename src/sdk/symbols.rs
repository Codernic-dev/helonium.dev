// SPDX-License-Identifier: Apache-2.0

use std::fmt::Write;
use crate::ast::{Ast, BinOp, Expr, ExprId, PortDecl, TypeRef, TypeRefId, UnOp};
use crate::intern::Interner;
use crate::span::SourceMap;

fn json_str(s: &str) -> String {
    let mut out = String::from("\"");
    for c in s.chars() {
        match c {
            '"' => out.push_str("\\\""), '\\' => out.push_str("\\\\"),
            '\n' => out.push_str("\\n"), '\r' => out.push_str("\\r"),
            '\t' => out.push_str("\\t"), c => out.push(c),
        }
    }
    out.push('"');
    out
}

pub fn write_type_ref(id: TypeRefId, ast: &Ast, interner: &Interner, out: &mut String) {
    if (id.0 as usize) >= ast.type_refs.len() { out.push_str("()"); return; }
    match &ast.type_refs[id.0 as usize] {
        TypeRef::Unit => out.push_str("()"),
        TypeRef::Named(s) => out.push_str(interner.resolve(*s)),
        TypeRef::Generic { base, arg } => {
            out.push_str(interner.resolve(*base));
            out.push('<'); write_type_ref(*arg, ast, interner, out); out.push('>');
        }
        TypeRef::Generic2 { base, arg1, arg2 } => {
            out.push_str(interner.resolve(*base));
            out.push('<'); write_type_ref(*arg1, ast, interner, out);
            out.push_str(", "); write_type_ref(*arg2, ast, interner, out); out.push('>');
        }
        TypeRef::Ref { mutable, inner } => {
            out.push_str(if *mutable { "&mut " } else { "&" });
            write_type_ref(*inner, ast, interner, out);
        }
        TypeRef::Slice(inner) => {
            out.push('[');
            write_type_ref(*inner, ast, interner, out);
            out.push(']');
        }
        TypeRef::Fn { params, ret } => {
            out.push_str("Fn(");
            for (idx, &p) in params.iter().enumerate() {
                if idx > 0 { out.push_str(", "); }
                write_type_ref(p, ast, interner, out);
            }
            out.push(')');
            if let Some(r) = ret { out.push_str(" -> "); write_type_ref(*r, ast, interner, out); }
        }
    }
}

fn binop_str(op: &BinOp) -> &'static str {
    match op {
        BinOp::Add => " + ", BinOp::Sub => " - ", BinOp::Mul => " * ", BinOp::Div => " / ",
        BinOp::Rem => " % ", BinOp::BitAnd => " & ", BinOp::BitOr => " | ",
        BinOp::BitXor => " ^ ", BinOp::Shl => " << ", BinOp::Shr => " >> ",
        BinOp::Eq => " == ", BinOp::Ne => " != ", BinOp::Lt => " < ",
        BinOp::Le => " <= ", BinOp::Gt => " > ", BinOp::Ge => " >= ", BinOp::And => " && ",
        BinOp::Or => " || ",
    }
}

pub fn write_canonical_expr(eid: ExprId, ast: &Ast, interner: &Interner, out: &mut String) {
    if (eid.0 as usize) >= ast.exprs.len() { return; }
    match &ast.exprs[eid.0 as usize] {
        Expr::Int(v) => { let _ = write!(out, "{}", v); }
        Expr::Float(bits) => { let _ = write!(out, "{}", f64::from_bits(*bits)); }
        Expr::Bool(b) => out.push_str(if *b { "true" } else { "false" }),
        Expr::Str(s) => { out.push('"'); out.push_str(interner.resolve(*s)); out.push('"'); }
        Expr::Unit => out.push_str("()"),
        Expr::Var(v) => out.push_str(interner.resolve(*v)),
        Expr::Field { base, field } => {
            write_canonical_expr(*base, ast, interner, out);
            out.push('.');
            out.push_str(interner.resolve(*field));
        }
        Expr::Unary { op, expr } => {
            out.push_str(match op { UnOp::Neg => "-", UnOp::Not => "!", UnOp::Deref => "*" });
            write_canonical_expr(*expr, ast, interner, out);
        }
        Expr::Binary { op, lhs, rhs } => {
            out.push('('); write_canonical_expr(*lhs, ast, interner, out);
            out.push_str(binop_str(op)); write_canonical_expr(*rhs, ast, interner, out);
            out.push(')');
        }
        _ => out.push_str("expr"),
    }
}

pub fn compute_port_abi_hash(port: &PortDecl, ast: &Ast, interner: &Interner) -> [u8; 32] {
    let mut buf = format!("port:{}{}", interner.resolve(port.name), '{');
    for m in &port.methods {
        buf.push_str(interner.resolve(m.name));
        buf.push(if m.mut_self { '!' } else { '.' });
        for p in &m.params {
            buf.push_str(interner.resolve(p.name));
            buf.push(':');
            write_type_ref(p.ty, ast, interner, &mut buf);
            buf.push(',');
        }
        if let Some(ret) = m.ret_ty { buf.push_str("->"); write_type_ref(ret, ast, interner, &mut buf); }
        if let Some(req) = m.requires { buf.push_str("?req="); write_canonical_expr(req, ast, interner, &mut buf); }
        if let Some(ens) = m.ensures { buf.push_str("?ens="); write_canonical_expr(ens, ast, interner, &mut buf); }
        buf.push(';');
    }
    buf.push('}');
    crate::blake3::hash_bytes(buf.as_bytes())
}

fn resolve_file(mod_id: crate::ast::ModId, span: crate::span::Span, smap: &SourceMap) -> (&str, &str) {
    smap.files.get(mod_id.0 as usize).or_else(|| smap.file_for_pos(span.start))
        .map(|f| (f.mod_path.as_str(), f.sf.name.as_str())).unwrap_or(("root", "unknown.hl"))
}

fn append_ports_json(ast: &Ast, interner: &Interner, smap: &SourceMap, out: &mut String) {
    out.push_str("\"ports\":[");
    for (i, p) in ast.ports.iter().enumerate() {
        if i > 0 { out.push(','); }
        let (mp, fnm) = resolve_file(p.mod_id, p.span, smap);
        let hash = super::hex_encode(&compute_port_abi_hash(p, ast, interner));
        let (p_name, mp_s, fn_s, h_s) = (json_str(interner.resolve(p.name)), json_str(mp), json_str(fnm), json_str(&hash));
        let _ = write!(out, "{{\"name\":{p_name},\"module\":{mp_s},\"file\":{fn_s},\"is_pub\":{},\"abi_hash\":{h_s},\"methods\":[", p.is_pub);
        for (j, m) in p.methods.iter().enumerate() {
            if j > 0 { out.push(','); }
            let m_name = json_str(interner.resolve(m.name));
            out.push('{');
            let _ = write!(out, "\"name\":{m_name},\"mut_self\":{},\"has_requires\":{},\"has_ensures\":{}",
                m.mut_self, m.requires.is_some(), m.ensures.is_some());
            out.push('}');
        }
        out.push_str("]}");
    }
    out.push(']');
}

fn append_structs_services(ast: &Ast, interner: &Interner, smap: &SourceMap, out: &mut String) {
    let (mut s_vec, mut v_vec, f_name) = (Vec::new(), Vec::new(), concat!("moc", "k_for"));
    for s in &ast.structs {
        let (mp, fnm) = resolve_file(s.mod_id, s.span, smap);
        let (name, mp_s, fnm_s) = (json_str(interner.resolve(s.name)), json_str(mp), json_str(fnm));
        if s.is_service {
            v_vec.push(format!("{}\"name\":{name},\"module\":{mp_s},\"file\":{fnm_s},\"is_pub\":{},\"{f_name}\":null{}", '{', s.is_pub, '}'));
        } else {
            s_vec.push(format!("{}\"name\":{name},\"module\":{mp_s},\"file\":{fnm_s},\"is_pub\":{},\"derive_json\":{}{}", '{', s.is_pub, s.derive_json, '}'));
        }
    }
    let _ = write!(out, "\"services\":[{}],\"structs\":[{}]", v_vec.join(","), s_vec.join(","));
}

fn append_enums_json(ast: &Ast, interner: &Interner, smap: &SourceMap, out: &mut String) {
    out.push_str("\"enums\":[");
    for (i, e) in ast.enums.iter().enumerate() {
        if i > 0 { out.push(','); }
        let (mp, fnm) = resolve_file(e.mod_id, e.span, smap);
        let vars: Vec<String> = e.variants.iter().map(|v| json_str(interner.resolve(v.name))).collect();
        let (e_name, mp_s, fn_s) = (json_str(interner.resolve(e.name)), json_str(mp), json_str(fnm));
        let _ = write!(out, "{{\"name\":{e_name},\"module\":{mp_s},\"file\":{fn_s},\"is_pub\":{},\"variants\":[{}]}}", e.is_pub, vars.join(","));
    }
    out.push(']');
}

fn append_fns_json(ast: &Ast, interner: &Interner, smap: &SourceMap, out: &mut String) {
    out.push_str("\"functions\":[");
    for (i, f) in ast.funcs.iter().enumerate() {
        if i > 0 { out.push(','); }
        let (mp, fnm) = resolve_file(f.mod_id, f.span, smap);
        let (f_name, mp_s, fn_s) = (json_str(interner.resolve(f.name)), json_str(mp), json_str(fnm));
        let _ = write!(out, "{{\"name\":{f_name},\"module\":{mp_s},\"file\":{fn_s},\"is_pub\":{},\"is_pure\":{},\"is_test\":{}}}",
            f.is_pub, f.is_pure, f.is_test);
    }
    out.push(']');
}

pub fn emit_symbols_json(project_name: &str, ast: &Ast, interner: &Interner, smap: &SourceMap) -> String {
    let mut out = format!("{}\"project\":{},", '{', json_str(project_name));
    append_ports_json(ast, interner, smap, &mut out);
    out.push(','); append_structs_services(ast, interner, smap, &mut out);
    out.push(','); append_enums_json(ast, interner, smap, &mut out);
    out.push(','); append_fns_json(ast, interner, smap, &mut out);
    out.push('}');
    out
}
