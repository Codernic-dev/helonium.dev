// Copyright (c) Tadeop. All rights reserved.
// Pure-Rust TypeScript AST parser for polyglot migration.

#[derive(Clone, Debug)]
pub struct TsParam { pub name: String, pub ty: String }

#[derive(Clone, Debug)]
pub struct TsFn {
    pub name: String, pub params: Vec<TsParam>, pub ret_ty: Option<String>,
    pub body_lines: Vec<String>, pub is_test: bool,
}

#[derive(Clone, Debug)]
pub struct TsInterface {
    pub name: String, pub fields: Vec<(String, String)>, pub methods: Vec<TsFn>,
}

#[derive(Clone, Debug)]
pub struct TsClass {
    pub name: String, pub fields: Vec<(String, String)>, pub methods: Vec<TsFn>,
}

#[derive(Clone, Debug)]
pub struct TsModule {
    pub stem: String, pub path: String, pub interfaces: Vec<TsInterface>,
    pub classes: Vec<TsClass>, pub funcs: Vec<TsFn>, pub raw_lines: usize,
}

pub fn parse_ts_module(stem: &str, path: &str, src: &str) -> TsModule {
    let lines: Vec<&str> = src.lines().collect();
    let raw_lines = lines.len();
    let (mut interfaces, mut classes, mut funcs) = (Vec::new(), Vec::new(), Vec::new());
    let mut i = 0usize;

    while i < lines.len() {
        let t = lines[i].trim();
        if t.starts_with("export interface ") || t.starts_with("interface ") {
            let (iface, next_i) = parse_interface_block(&lines, i);
            interfaces.push(iface);
            i = next_i;
        } else if t.starts_with("export class ") || t.starts_with("class ") {
            let (cls, next_i) = parse_class_block(&lines, i);
            classes.push(cls);
            i = next_i;
        } else if t.starts_with("export function ") || t.starts_with("function ") {
            let (f, next_i) = parse_fn_block(&lines, i);
            funcs.push(f);
            i = next_i;
        } else if t.starts_with("test(") || t.starts_with("it(") {
            let (f, next_i) = parse_test_block(&lines, i);
            funcs.push(f);
            i = next_i;
        } else {
            i += 1;
        }
    }
    TsModule { stem: stem.to_string(), path: path.to_string(), interfaces, classes, funcs, raw_lines }
}

fn parse_interface_block(lines: &[&str], start: usize) -> (TsInterface, usize) {
    let name = extract_decl_name(lines[start].trim(), "interface");
    let (mut fields, mut methods) = (Vec::new(), Vec::new());
    let mut i = start + 1;
    while i < lines.len() {
        let t = lines[i].trim();
        if t.starts_with('}') { i += 1; break; }
        if t.contains('(') && t.contains(')') {
            let (name, params, ret_ty) = parse_fn_signature(t);
            methods.push(TsFn { name, params, ret_ty, body_lines: Vec::new(), is_test: false });
        } else if let Some((fname, fty)) = parse_field_decl(t) {
            fields.push((fname, fty));
        }
        i += 1;
    }
    (TsInterface { name, fields, methods }, i)
}

fn parse_class_block(lines: &[&str], start: usize) -> (TsClass, usize) {
    let name = extract_decl_name(lines[start].trim(), "class");
    let (mut fields, mut methods) = (Vec::new(), Vec::new());
    let mut i = start + 1;
    while i < lines.len() {
        let t = lines[i].trim();
        if t.starts_with('}') { i += 1; break; }
        if t.starts_with("constructor(") {
            extract_constructor_params(t, &mut fields);
            i += 1;
        } else if t.contains('(') && !t.starts_with("if ") && !t.starts_with("while ") {
            let (m, next_i) = parse_fn_block(lines, i);
            methods.push(m);
            i = next_i;
        } else {
            i += 1;
        }
    }
    (TsClass { name, fields, methods }, i)
}

fn parse_fn_block(lines: &[&str], start: usize) -> (TsFn, usize) {
    let (name, params, ret_ty) = parse_fn_signature(lines[start].trim());
    let is_test = name.starts_with("test_") || name.starts_with("test");
    let (body_lines, next_i) = collect_brace_body(lines, start);
    (TsFn { name, params, ret_ty, body_lines, is_test }, next_i)
}

fn parse_test_block(lines: &[&str], start: usize) -> (TsFn, usize) {
    let name = format!("test_case_{}", start);
    let (body_lines, next_i) = collect_brace_body(lines, start);
    (TsFn { name, params: Vec::new(), ret_ty: None, body_lines, is_test: true }, next_i)
}

fn collect_brace_body(lines: &[&str], start: usize) -> (Vec<String>, usize) {
    let mut body = Vec::new();
    let (mut depth, mut i, mut started) = (0usize, start, false);
    while i < lines.len() {
        for ch in lines[i].chars() {
            if ch == '{' { depth += 1; started = true; }
            else if ch == '}' { depth = depth.saturating_sub(1); }
        }
        if started && i > start {
            let t = lines[i].trim();
            if !t.is_empty() && (depth > 0 || !t.starts_with('}')) { body.push(t.to_string()); }
        }
        i += 1;
        if started && depth == 0 { break; }
    }
    (body, i)
}

fn extract_decl_name(header: &str, keyword: &str) -> String {
    let after_kw = header.split(keyword).nth(1).unwrap_or("").trim();
    after_kw.split('{').next().unwrap_or("").split_whitespace().next().unwrap_or("").to_string()
}

fn parse_field_decl(line: &str) -> Option<(String, String)> {
    let (fname, fty) = line.trim_end_matches(';').trim().split_once(':')?;
    Some((fname.trim().to_string(), fty.trim().to_string()))
}

fn extract_constructor_params(line: &str, fields: &mut Vec<(String, String)>) {
    let open = line.find('(').unwrap_or(0);
    let close = line.rfind(')').unwrap_or(line.len());
    for p in line[open + 1..close].split(',') {
        let p = p.trim().trim_start_matches("private ").trim_start_matches("public ");
        if let Some((pname, pty)) = parse_field_decl(p) { fields.push((pname, pty)); }
    }
}

fn parse_fn_signature(header: &str) -> (String, Vec<TsParam>, Option<String>) {
    let clean = header.trim_start_matches("export ").trim_start_matches("function ").trim();
    let open = clean.find('(').unwrap_or(0);
    let name = clean[..open].trim().to_string();
    let rest = &clean[open + 1..];
    let close = rest.rfind(')').unwrap_or(rest.len());
    let ret_ty = rest[close + 1..].trim().strip_prefix(':').map(|s| s.split('{').next().unwrap_or("").trim().to_string());

    let mut params = Vec::new();
    for p in rest[..close].split(',') {
        if let Some((pname, pty)) = parse_field_decl(p.trim()) {
            params.push(TsParam { name: pname, ty: pty });
        }
    }
    (name, params, ret_ty)
}
