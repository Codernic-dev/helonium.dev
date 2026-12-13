// SPDX-License-Identifier: Apache-2.0

use crate::rt::db::types::Cell;

pub fn parse_sql_literal(tok: &str) -> Cell {
    if let Some(stripped) = tok.strip_prefix('\'').and_then(|s| s.strip_suffix('\'')) {
        Cell::Text(stripped.to_string())
    } else if tok.eq_ignore_ascii_case("NULL") {
        Cell::Null
    } else if tok.eq_ignore_ascii_case("TRUE") {
        Cell::Bool(true)
    } else if tok.eq_ignore_ascii_case("FALSE") {
        Cell::Bool(false)
    } else if let Ok(n) = tok.parse::<i64>() {
        Cell::Int(n)
    } else {
        Cell::Text(tok.to_string())
    }
}

fn lex_quoted_str(sql: &str, bytes: &[u8], i: &mut usize) -> String {
    let mut s = String::from("'");
    *i += 1;
    while *i < bytes.len() {
        if bytes[*i] == b'\'' {
            if *i + 1 < bytes.len() && bytes[*i + 1] == b'\'' {
                s.push('\'');
                *i += 2;
                continue;
            }
            *i += 1;
            break;
        }
        let ch = sql[*i..].chars().next().unwrap_or('?');
        s.push(ch);
        *i += ch.len_utf8();
    }
    s.push('\'');
    s
}

fn lex_op_or_sym(sql: &str, bytes: &[u8], i: &mut usize) -> Option<String> {
    let b = bytes[*i];
    let next = bytes.get(*i + 1).copied().unwrap_or(0);
    if matches!(
        (b, next),
        (b'!', b'=') | (b'<', b'=') | (b'>', b'=') | (b'<', b'>') | (b'=', b'=')
    ) {
        let op = sql[*i..*i + 2].to_string();
        *i += 2;
        return Some(op);
    }
    if matches!(b, b'(' | b')' | b',' | b'=' | b'<' | b'>' | b'*' | b'-') {
        let sym = (b as char).to_string();
        *i += 1;
        return Some(sym);
    }
    None
}

fn lex_word(sql: &str, bytes: &[u8], i: &mut usize) -> String {
    let start = *i;
    while *i < bytes.len()
        && !bytes[*i].is_ascii_whitespace()
        && !matches!(bytes[*i], b'(' | b')' | b',' | b'=' | b'<' | b'>' | b';' | b'\'')
    {
        *i += 1;
    }
    sql[start..*i].to_string()
}

pub fn tokenize_sql(sql: &str) -> Vec<String> {
    let mut out = Vec::new();
    let bytes = sql.as_bytes();
    let mut i = 0;
    while i < bytes.len() {
        let b = bytes[i];
        if b.is_ascii_whitespace() || b == b';' {
            i += 1;
            continue;
        }
        if b == b'\'' {
            out.push(lex_quoted_str(sql, bytes, &mut i));
            continue;
        }
        if let Some(op) = lex_op_or_sym(sql, bytes, &mut i) {
            out.push(op);
            continue;
        }
        out.push(lex_word(sql, bytes, &mut i));
    }
    out
}
