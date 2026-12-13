// SPDX-License-Identifier: Apache-2.0

use crate::rt::json::value::JsonVal;

pub struct JsonParser<'a> {
    pub bytes: &'a [u8],
    pub src: &'a str,
    pub pos: usize,
}

impl<'a> JsonParser<'a> {
    pub fn skip_ws(&mut self) {
        while self.pos < self.bytes.len() && matches!(self.bytes[self.pos], b' ' | b'\n' | b'\r' | b'\t') {
            self.pos += 1;
        }
    }

    pub fn peek(&self) -> u8 {
        self.bytes.get(self.pos).copied().unwrap_or(0)
    }
}

pub fn parse_json_str(src: &str) -> Option<JsonVal> {
    let mut p = JsonParser { bytes: src.as_bytes(), src, pos: 0 };
    p.skip_ws();
    let v = parse_val(&mut p)?;
    p.skip_ws();
    if p.pos == p.bytes.len() { Some(v) } else { None }
}

fn parse_literal(p: &mut JsonParser) -> Option<JsonVal> {
    if p.src[p.pos..].starts_with("true") {
        p.pos += 4;
        Some(JsonVal::Bool(true))
    } else if p.src[p.pos..].starts_with("false") {
        p.pos += 5;
        Some(JsonVal::Bool(false))
    } else if p.src[p.pos..].starts_with("null") {
        p.pos += 4;
        Some(JsonVal::Null)
    } else {
        None
    }
}

pub fn parse_val(p: &mut JsonParser) -> Option<JsonVal> {
    p.skip_ws();
    match p.peek() {
        b'"' => parse_str(p).map(JsonVal::Str),
        0x7b => parse_obj(p),
        0x5b => parse_arr(p),
        b't' | b'f' | b'n' => parse_literal(p),
        b'-' | b'0'..=b'9' => parse_num(p),
        _ => None,
    }
}

fn parse_escaped(p: &mut JsonParser, out: &mut String) -> Option<()> {
    p.pos += 1;
    if p.pos >= p.bytes.len() { return None; }
    match p.bytes[p.pos] {
        b'"' => out.push('"'),
        b'\\' => out.push('\\'),
        b'/' => out.push('/'),
        b'n' => out.push('\n'),
        b'r' => out.push('\r'),
        b't' => out.push('\t'),
        other => out.push(other as char),
    }
    p.pos += 1;
    Some(())
}

pub fn parse_str(p: &mut JsonParser) -> Option<String> {
    if p.peek() != b'"' { return None; }
    p.pos += 1;
    let mut out = String::new();
    while p.pos < p.bytes.len() {
        let b = p.bytes[p.pos];
        if b == b'"' {
            p.pos += 1;
            return Some(out);
        }
        if b == b'\\' {
            parse_escaped(p, &mut out)?;
        } else {
            let ch = p.src[p.pos..].chars().next()?;
            out.push(ch);
            p.pos += ch.len_utf8();
        }
    }
    None
}

pub fn parse_num(p: &mut JsonParser) -> Option<JsonVal> {
    let start = p.pos;
    if p.peek() == b'-' { p.pos += 1; }
    let mut is_float = false;
    while p.pos < p.bytes.len() {
        match p.bytes[p.pos] {
            b'0'..=b'9' => p.pos += 1,
            b'.' => { is_float = true; p.pos += 1; }
            b'e' | b'E' => {
                is_float = true;
                p.pos += 1;
                if p.pos < p.bytes.len() && (p.bytes[p.pos] == b'+' || p.bytes[p.pos] == b'-') {
                    p.pos += 1;
                }
            }
            _ => break,
        }
    }
    let s = &p.src[start..p.pos];
    if is_float {
        s.parse::<f64>().ok().map(JsonVal::Float)
    } else if let Ok(i) = s.parse::<i64>() {
        Some(JsonVal::Int(i))
    } else {
        s.parse::<f64>().ok().map(JsonVal::Float)
    }
}

pub fn parse_arr(p: &mut JsonParser) -> Option<JsonVal> {
    p.pos += 1;
    let mut items = Vec::new();
    p.skip_ws();
    if p.peek() == 0x5d {
        p.pos += 1;
        return Some(JsonVal::Array(items));
    }
    while p.pos < p.bytes.len() {
        items.push(parse_val(p)?);
        p.skip_ws();
        if p.peek() == b',' {
            p.pos += 1;
        } else if p.peek() == 0x5d {
            p.pos += 1;
            break;
        } else {
            return None;
        }
    }
    Some(JsonVal::Array(items))
}

pub fn parse_obj(p: &mut JsonParser) -> Option<JsonVal> {
    p.pos += 1;
    let mut entries = Vec::new();
    p.skip_ws();
    if p.peek() == 0x7d {
        p.pos += 1;
        return Some(JsonVal::Object(entries));
    }
    while p.pos < p.bytes.len() {
        p.skip_ws();
        let key = parse_str(p)?;
        p.skip_ws();
        if p.peek() != b':' { return None; }
        p.pos += 1;
        let val = parse_val(p)?;
        entries.push((key, val));
        p.skip_ws();
        if p.peek() == b',' {
            p.pos += 1;
        } else if p.peek() == 0x7d {
            p.pos += 1;
            break;
        } else {
            return None;
        }
    }
    Some(JsonVal::Object(entries))
}
