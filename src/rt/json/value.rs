// SPDX-License-Identifier: Apache-2.0

use std::sync::{Mutex, OnceLock};

#[derive(Clone, Debug, PartialEq)]
pub enum JsonVal {
    Invalid,
    Null,
    Bool(bool),
    Int(i64),
    Float(f64),
    Str(String),
    Array(Vec<JsonVal>),
    Object(Vec<(String, JsonVal)>),
}

static JSON_TABLE: OnceLock<Mutex<Vec<JsonVal>>> = OnceLock::new();

pub fn table() -> &'static Mutex<Vec<JsonVal>> {
    JSON_TABLE.get_or_init(|| {
        let mut v = Vec::with_capacity(128);
        v.push(JsonVal::Invalid);
        Mutex::new(v)
    })
}

pub fn alloc_json(val: JsonVal) -> u64 {
    let mut g = table().lock().unwrap_or_else(|e| e.into_inner());
    let id = g.len() as u64;
    g.push(val);
    id
}

pub fn escape_json_string(s: &str) -> String {
    let mut out = String::with_capacity(s.len() + 4);
    for ch in s.chars() {
        match ch {
            '"' => out.push_str("\\\""),
            '\\' => out.push_str("\\\\"),
            '\n' => out.push_str("\\n"),
            '\r' => out.push_str("\\r"),
            '\t' => out.push_str("\\t"),
            c if (c as u32) < 0x20 => out.push_str(&format!("\\u{:04x}", c as u32)),
            c => out.push(c),
        }
    }
    out
}

fn stringify_composite(val: &JsonVal, out: &mut String) {
    match val {
        JsonVal::Array(items) => {
            out.push('[');
            for (i, item) in items.iter().enumerate() {
                if i > 0 { out.push(','); }
                stringify_val(item, out);
            }
            out.push(']');
        }
        JsonVal::Object(entries) => {
            out.push('{');
            for (i, (k, v)) in entries.iter().enumerate() {
                if i > 0 { out.push(','); }
                out.push('"');
                out.push_str(&escape_json_string(k));
                out.push_str("\":");
                stringify_val(v, out);
            }
            out.push('}');
        }
        _ => {}
    }
}

pub fn stringify_val(val: &JsonVal, out: &mut String) {
    match val {
        JsonVal::Invalid | JsonVal::Null => out.push_str("null"),
        JsonVal::Bool(b) => out.push_str(if *b { "true" } else { "false" }),
        JsonVal::Int(n) => out.push_str(&n.to_string()),
        JsonVal::Float(f) => {
            if f.is_finite() {
                out.push_str(&f.to_string());
            } else {
                out.push_str("null");
            }
        }
        JsonVal::Str(s) => {
            out.push('"');
            out.push_str(&escape_json_string(s));
            out.push('"');
        }
        JsonVal::Array(_) | JsonVal::Object(_) => stringify_composite(val, out),
    }
}

pub fn upsert_obj(h: usize, key: String, val: JsonVal) {
    let mut g = table().lock().unwrap_or_else(|e| e.into_inner());
    if let Some(JsonVal::Object(entries)) = g.get_mut(h) {
        if let Some((_, existing)) = entries.iter_mut().find(|(k, _)| *k == key) {
            *existing = val;
        } else {
            entries.push((key, val));
        }
    }
}

pub fn push_arr(h: usize, val: JsonVal) {
    let mut g = table().lock().unwrap_or_else(|e| e.into_inner());
    if let Some(JsonVal::Array(items)) = g.get_mut(h) {
        items.push(val);
    }
}
