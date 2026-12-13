// Copyright (c) Tadeop. All rights reserved.
// Pure-Rust Python 3 AST parser for polyglot migration.

#[derive(Clone, Debug)]
pub struct PyParam {
    pub name: String,
    pub ty: String,
}

#[derive(Clone, Debug)]
pub struct PyFn {
    pub name: String,
    pub params: Vec<PyParam>,
    pub ret_ty: Option<String>,
    pub body_lines: Vec<String>,
    pub is_method: bool,
    pub is_test: bool,
}

#[derive(Clone, Debug)]
pub struct PyClass {
    pub name: String,
    pub base: Option<String>,
    pub fields: Vec<(String, String)>,
    pub methods: Vec<PyFn>,
}

#[derive(Clone, Debug)]
pub struct PyModule {
    pub stem: String,
    pub path: String,
    pub classes: Vec<PyClass>,
    pub funcs: Vec<PyFn>,
    pub raw_lines: usize,
}

pub fn parse_py_module(stem: &str, path: &str, src: &str) -> PyModule {
    let lines: Vec<&str> = src.lines().collect();
    let raw_lines = lines.len();
    let mut classes = Vec::new();
    let mut funcs = Vec::new();
    let mut i = 0usize;

    while i < lines.len() {
        let line = lines[i].trim();
        if line.starts_with("class ") {
            let (cls, next_i) = parse_class_block(&lines, i);
            classes.push(cls);
            i = next_i;
        } else if line.starts_with("def ") {
            let (f, next_i) = parse_fn_block(&lines, i, false);
            funcs.push(f);
            i = next_i;
        } else {
            i += 1;
        }
    }

    PyModule { stem: stem.to_string(), path: path.to_string(), classes, funcs, raw_lines }
}

fn parse_class_block(lines: &[&str], start: usize) -> (PyClass, usize) {
    let header = lines[start].trim();
    let (name, base) = extract_class_header(header);
    let mut fields = Vec::new();
    let mut methods = Vec::new();
    let mut i = start + 1;

    while i < lines.len() {
        let raw = lines[i];
        if raw.trim().is_empty() { i += 1; continue; }
        let indent = raw.len() - raw.trim_start().len();
        if indent == 0 { break; }

        let trimmed = raw.trim();
        if trimmed.starts_with("def ") {
            let (m, next_i) = parse_fn_block(lines, i, true);
            if m.name == "__init__" {
                for p in &m.params { fields.push((p.name.clone(), p.ty.clone())); }
            } else {
                methods.push(m);
            }
            i = next_i;
        } else if let Some((f_name, f_ty)) = parse_type_annotation(trimmed) {
            fields.push((f_name, f_ty));
            i += 1;
        } else {
            i += 1;
        }
    }
    (PyClass { name, base, fields, methods }, i)
}

fn extract_class_header(line: &str) -> (String, Option<String>) {
    let after_class = line.strip_prefix("class ").unwrap_or(line).trim_end_matches(':').trim();
    if let Some(open) = after_class.find('(') {
        let name = after_class[..open].trim().to_string();
        let close = after_class.rfind(')').unwrap_or(after_class.len());
        let base = after_class[open + 1..close].trim().to_string();
        (name, if base.is_empty() { None } else { Some(base) })
    } else {
        (after_class.to_string(), None)
    }
}

fn parse_fn_block(lines: &[&str], start: usize, is_method: bool) -> (PyFn, usize) {
    let header = lines[start].trim();
    let (name, params, ret_ty) = parse_fn_signature(header);
    let is_test = name.starts_with("test_") || name.starts_with("test");
    let mut body_lines = Vec::new();
    let mut i = start + 1;

    while i < lines.len() {
        let raw = lines[i];
        if raw.trim().is_empty() { i += 1; continue; }
        let indent = raw.len() - raw.trim_start().len();
        if is_method && indent <= 4 && !raw.trim().starts_with("def ") { break; }
        if !is_method && indent == 0 { break; }
        let trimmed = raw.trim();
        if trimmed.starts_with("def ") || (indent == 4 && is_method && trimmed.starts_with("def ")) {
            break;
        }
        body_lines.push(trimmed.to_string());
        i += 1;
    }
    (PyFn { name, params, ret_ty, body_lines, is_method, is_test }, i)
}

fn parse_fn_signature(header: &str) -> (String, Vec<PyParam>, Option<String>) {
    let after_def = header.strip_prefix("def ").unwrap_or(header).trim();
    let open_paren = after_def.find('(').unwrap_or(0);
    let name = after_def[..open_paren].trim().to_string();
    let rest = &after_def[open_paren + 1..];
    let close_paren = rest.rfind(')').unwrap_or(rest.len());
    let params_str = &rest[..close_paren];

    let mut ret_ty = None;
    if let Some(arrow) = rest[close_paren..].find("->") {
        let r = rest[close_paren + arrow + 2..].trim_end_matches(':').trim();
        if !r.is_empty() { ret_ty = Some(r.to_string()); }
    }

    let mut params = Vec::new();
    for p in params_str.split(',') {
        let p = p.trim();
        if p.is_empty() || p == "self" || p == "cls" { continue; }
        if let Some((pname, pty)) = parse_type_annotation(p) {
            params.push(PyParam { name: pname, ty: pty });
        } else {
            params.push(PyParam { name: p.to_string(), ty: "int".into() });
        }
    }
    (name, params, ret_ty)
}

fn parse_type_annotation(s: &str) -> Option<(String, String)> {
    let colon = s.find(':')?;
    let name = s[..colon].trim().to_string();
    let ty_part = s[colon + 1..].split('=').next()?.trim().to_string();
    if name.chars().all(|c| c.is_alphanumeric() || c == '_') {
        Some((name, ty_part))
    } else {
        None
    }
}
