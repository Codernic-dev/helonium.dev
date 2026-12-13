// Copyright (c) Tadeop. All rights reserved.
// Pure-Rust Go package AST parser for polyglot migration.

#[derive(Clone, Debug)]
pub struct GoParam { pub name: String, pub ty: String }

#[derive(Clone, Debug)]
pub struct GoFn {
    pub receiver: Option<String>, pub receiver_var: Option<String>,
    pub name: String, pub params: Vec<GoParam>,
    pub ret_ty: Option<String>, pub body_lines: Vec<String>, pub is_test: bool,
}

#[derive(Clone, Debug)]
pub struct GoInterface {
    pub name: String, pub methods: Vec<GoFn>,
}

#[derive(Clone, Debug)]
pub struct GoStruct {
    pub name: String, pub fields: Vec<(String, String)>,
}

#[derive(Clone, Debug)]
pub struct GoModule {
    pub stem: String, pub path: String, pub interfaces: Vec<GoInterface>,
    pub structs: Vec<GoStruct>, pub funcs: Vec<GoFn>, pub raw_lines: usize,
}

pub fn parse_go_module(stem: &str, path: &str, src: &str) -> GoModule {
    let lines: Vec<&str> = src.lines().collect();
    let raw_lines = lines.len();
    let (mut interfaces, mut structs, mut funcs) = (Vec::new(), Vec::new(), Vec::new());
    let mut i = 0usize;

    while i < lines.len() {
        let t = lines[i].trim();
        if t.starts_with("type ") && t.contains(" interface") {
            let (iface, next_i) = parse_go_interface(&lines, i);
            interfaces.push(iface);
            i = next_i;
        } else if t.starts_with("type ") && t.contains(" struct") {
            let (st, next_i) = parse_go_struct(&lines, i);
            structs.push(st);
            i = next_i;
        } else if t.starts_with("func ") {
            let (f, next_i) = parse_go_fn(&lines, i);
            funcs.push(f);
            i = next_i;
        } else {
            i += 1;
        }
    }
    GoModule { stem: stem.to_string(), path: path.to_string(), interfaces, structs, funcs, raw_lines }
}

fn parse_go_interface(lines: &[&str], start: usize) -> (GoInterface, usize) {
    let name = lines[start].split_whitespace().nth(1).unwrap_or("").trim().to_string();
    let mut methods = Vec::new();
    let mut i = start + 1;
    while i < lines.len() {
        let t = lines[i].trim();
        if t.starts_with('}') { i += 1; break; }
        if t.contains('(') && t.contains(')') {
            let (mname, params, ret_ty) = parse_go_fn_signature(t);
            methods.push(GoFn { receiver: None, receiver_var: None, name: mname, params, ret_ty, body_lines: Vec::new(), is_test: false });
        }
        i += 1;
    }
    (GoInterface { name, methods }, i)
}

fn parse_go_struct(lines: &[&str], start: usize) -> (GoStruct, usize) {
    let name = lines[start].split_whitespace().nth(1).unwrap_or("").trim().to_string();
    let mut fields = Vec::new();
    let mut i = start + 1;
    while i < lines.len() {
        let t = lines[i].trim();
        if t.starts_with('}') { i += 1; break; }
        let parts: Vec<&str> = t.split_whitespace().collect();
        if parts.len() >= 2 {
            fields.push((parts[0].to_string(), parts[1].to_string()));
        } else if parts.len() == 1 && !parts[0].is_empty() {
            fields.push((parts[0].to_string(), parts[0].to_string()));
        }
        i += 1;
    }
    (GoStruct { name, fields }, i)
}

fn parse_go_fn(lines: &[&str], start: usize) -> (GoFn, usize) {
    let header = lines[start].trim();
    let (receiver, receiver_var, after_recv) = extract_go_receiver(header);
    let (name, params, ret_ty) = parse_go_fn_signature(after_recv);
    let is_test = name.starts_with("Test") || name.starts_with("test_");
    let (body_lines, next_i) = collect_go_brace_body(lines, start);
    (GoFn { receiver, receiver_var, name, params, ret_ty, body_lines, is_test }, next_i)
}

fn extract_go_receiver(header: &str) -> (Option<String>, Option<String>, &str) {
    let after_func = header.strip_prefix("func ").unwrap_or(header).trim();
    if after_func.starts_with('(') {
        let close = after_func.find(')').unwrap_or(0);
        let recv_part = &after_func[1..close];
        let var = recv_part.split_whitespace().next().map(|s| s.to_string());
        let ty = recv_part.split_whitespace().last().unwrap_or("").trim_start_matches('*');
        (Some(ty.to_string()), var, after_func[close + 1..].trim())
    } else {
        (None, None, after_func)
    }
}

fn parse_go_fn_signature(sig: &str) -> (String, Vec<GoParam>, Option<String>) {
    let open = sig.find('(').unwrap_or(0);
    let name = sig[..open].trim().to_string();
    let rest = &sig[open + 1..];
    let close = rest.find(')').unwrap_or(rest.len());
    let params_str = &rest[..close];
    let after_paren = rest[close + 1..].trim().trim_end_matches('{').trim();
    let ret_ty = if after_paren.is_empty() { None } else { Some(after_paren.to_string()) };

    let mut params = Vec::new();
    for p in params_str.split(',') {
        let parts: Vec<&str> = p.split_whitespace().collect();
        if parts.len() >= 2 {
            params.push(GoParam { name: parts[0].to_string(), ty: parts[1].to_string() });
        } else if parts.len() == 1 && !parts[0].is_empty() {
            params.push(GoParam { name: format!("arg_{}", params.len()), ty: parts[0].to_string() });
        }
    }
    (name, params, ret_ty)
}

fn collect_go_brace_body(lines: &[&str], start: usize) -> (Vec<String>, usize) {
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
