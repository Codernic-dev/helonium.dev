// SPDX-License-Identifier: Apache-2.0

use crate::rt::ffi::{read_arg, slice_to_str, write_ret};
use crate::rt::json::value::{alloc_json, table, JsonVal};
use crate::rt::store::alloc_rt_str;
use crate::rt::RtOp;

fn strip_comment(line: &str) -> &str {
    let mut in_str = false;
    for (i, c) in line.char_indices() {
        if c == '"' { in_str = !in_str; }
        else if c == '#' && !in_str { return &line[..i]; }
    }
    line
}

fn parse_toml_val(val_str: &str) -> JsonVal {
    let s = val_str.trim();
    if s == "true" { return JsonVal::Bool(true); }
    if s == "false" { return JsonVal::Bool(false); }
    if (s.starts_with('"') && s.ends_with('"') && s.len() >= 2)
        || (s.starts_with('\'') && s.ends_with('\'') && s.len() >= 2)
    {
        let inner = &s[1..s.len() - 1];
        let unesc = inner.replace("\\\"", "\"").replace("\\\\", "\\")
            .replace("\\n", "\n").replace("\\t", "\t");
        return JsonVal::Str(unesc);
    }
    if let Ok(i) = s.parse::<i64>() { return JsonVal::Int(i); }
    if let Ok(f) = s.parse::<f64>() { return JsonVal::Float(f); }
    JsonVal::Str(s.to_string())
}

pub fn parse_toml_str(raw: &str) -> JsonVal {
    let mut entries = Vec::new();
    let mut sec = String::new();
    for line in raw.lines() {
        let trimmed = strip_comment(line).trim();
        if trimmed.is_empty() { continue; }
        if trimmed.starts_with('[') && trimmed.ends_with(']') {
            sec = trimmed[1..trimmed.len() - 1].trim().to_string();
            continue;
        }
        if let Some((k, v)) = trimmed.split_once('=') {
            let key = k.trim();
            let val = parse_toml_val(v);
            if !sec.is_empty() {
                entries.push((format!("{sec}.{key}"), val.clone()));
            }
            entries.push((key.to_string(), val));
        }
    }
    JsonVal::Object(entries)
}

pub fn stringify_toml(val: &JsonVal) -> String {
    let mut out = String::new();
    if let JsonVal::Object(entries) = val {
        for (k, v) in entries {
            match v {
                JsonVal::Str(s) => { out.push_str(&format!("{k} = \"{s}\"\n")); }
                JsonVal::Int(n) => { out.push_str(&format!("{k} = {n}\n")); }
                JsonVal::Float(f) => { out.push_str(&format!("{k} = {f}\n")); }
                JsonVal::Bool(b) => { out.push_str(&format!("{k} = {b}\n")); }
                _ => {}
            }
        }
    }
    out
}

pub fn parse_csv_records(raw: &str) -> Vec<Vec<String>> {
    let mut records = Vec::new();
    let mut row = Vec::new();
    let mut field = String::new();
    let mut in_quotes = false;
    let mut chars = raw.chars().peekable();
    while let Some(ch) = chars.next() {
        if in_quotes {
            if ch == '"' {
                if chars.peek() == Some(&'"') {
                    chars.next();
                    field.push('"');
                } else { in_quotes = false; }
            } else { field.push(ch); }
        } else {
            match ch {
                '"' => in_quotes = true,
                ',' => { row.push(std::mem::take(&mut field)); }
                '\r' => {
                    if chars.peek() == Some(&'\n') { chars.next(); }
                    row.push(std::mem::take(&mut field));
                    records.push(std::mem::take(&mut row));
                }
                '\n' => {
                    row.push(std::mem::take(&mut field));
                    records.push(std::mem::take(&mut row));
                }
                _ => field.push(ch),
            }
        }
    }
    if !field.is_empty() || !row.is_empty() {
        row.push(field);
        records.push(row);
    }
    records
}

pub fn stringify_csv(val: &JsonVal) -> String {
    let mut out = String::new();
    if let JsonVal::Array(rows) = val {
        for (r_idx, row) in rows.iter().enumerate() {
            if r_idx > 0 { out.push('\n'); }
            if let JsonVal::Array(cells) = row {
                for (c_idx, cell) in cells.iter().enumerate() {
                    if c_idx > 0 { out.push(','); }
                    let s = match cell {
                        JsonVal::Str(t) => t.clone(),
                        JsonVal::Int(n) => n.to_string(),
                        JsonVal::Float(f) => f.to_string(),
                        JsonVal::Bool(b) => (if *b { "true" } else { "false" }).to_string(),
                        _ => String::new(),
                    };
                    if s.contains(',') || s.contains('"') || s.contains('\n') || s.contains('\r') {
                        out.push('"');
                        out.push_str(&s.replace('"', "\"\""));
                        out.push('"');
                    } else { out.push_str(&s); }
                }
            }
        }
    }
    out
}

fn put_str_ret(rets_ptr: usize, s: String) -> u64 {
    let (p, l) = alloc_rt_str(s);
    write_ret(rets_ptr, 0, p);
    write_ret(rets_ptr, 1, l);
    0
}

fn dispatch_toml(op: u64, args_ptr: usize, rets_ptr: usize) -> Option<u64> {
    let a = |i: usize| read_arg(args_ptr, i);
    match op {
        x if x == RtOp::TomlParse as u64 => {
            Some(alloc_json(parse_toml_str(slice_to_str(a(0), a(1)))))
        }
        x if x == RtOp::TomlStringify as u64 => {
            let g = table().lock().unwrap_or_else(|e| e.into_inner());
            let s = g.get(a(0) as usize).map(stringify_toml).unwrap_or_default();
            Some(put_str_ret(rets_ptr, s))
        }
        _ => None,
    }
}

fn dispatch_csv(op: u64, args_ptr: usize, rets_ptr: usize) -> Option<u64> {
    let a = |i: usize| read_arg(args_ptr, i);
    match op {
        x if x == RtOp::CsvParse as u64 => {
            let recs = parse_csv_records(slice_to_str(a(0), a(1)));
            let arr = JsonVal::Array(recs.into_iter().map(|r| {
                JsonVal::Array(r.into_iter().map(JsonVal::Str).collect())
            }).collect());
            Some(alloc_json(arr))
        }
        x if x == RtOp::CsvRowCount as u64 => {
            Some(parse_csv_records(slice_to_str(a(0), a(1))).len() as u64)
        }
        x if x == RtOp::CsvCellGet as u64 => {
            let recs = parse_csv_records(slice_to_str(a(0), a(1)));
            let (r, c) = (a(2) as usize, a(3) as usize);
            let val = recs.get(r).and_then(|row| row.get(c)).cloned().unwrap_or_default();
            Some(put_str_ret(rets_ptr, val))
        }
        x if x == RtOp::CsvStringify as u64 => {
            let g = table().lock().unwrap_or_else(|e| e.into_inner());
            let s = g.get(a(0) as usize).map(stringify_csv).unwrap_or_default();
            Some(put_str_ret(rets_ptr, s))
        }
        _ => None,
    }
}

pub fn dispatch(op: u64, args_ptr: usize, rets_ptr: usize) -> u64 {
    if let Some(r) = dispatch_toml(op, args_ptr, rets_ptr) { return r; }
    if let Some(r) = dispatch_csv(op, args_ptr, rets_ptr) { return r; }
    0
}
