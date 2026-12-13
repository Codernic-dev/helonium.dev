// SPDX-License-Identifier: Apache-2.0

use std::str::FromStr;
use super::token::Tok;

pub(crate) fn scan_number(src: &str, bytes: &[u8], i: &mut usize, start: usize) -> Result<Tok, ()> {
    let len = bytes.len();
    if bytes[*i] == b'0' && *i + 1 < len && (bytes[*i + 1] == b'x' || bytes[*i + 1] == b'X') {
        return scan_hex_number(bytes, i).map(Tok::Int);
    }
    scan_dec_or_float(src, bytes, i, start)
}

fn scan_hex_number(bytes: &[u8], i: &mut usize) -> Result<i64, ()> {
    *i += 2;
    let hex_start = *i;
    let mut val: i64 = 0;
    while *i < bytes.len() && (bytes[*i].is_ascii_hexdigit() || bytes[*i] == b'_') {
        let c = bytes[*i];
        if c != b'_' {
            let d = match c {
                b'0'..=b'9' => (c - b'0') as i64,
                b'a'..=b'f' => (c - b'a' + 10) as i64,
                b'A'..=b'F' => (c - b'A' + 10) as i64,
                _ => 0,
            };
            val = val.wrapping_mul(16).wrapping_add(d);
        }
        *i += 1;
    }
    if *i == hex_start { Err(()) } else { Ok(val) }
}

fn scan_dec_or_float(src: &str, bytes: &[u8], i: &mut usize, start: usize) -> Result<Tok, ()> {
    let mut val: i64 = 0;
    while *i < bytes.len() && (bytes[*i].is_ascii_digit() || bytes[*i] == b'_') {
        if bytes[*i] != b'_' {
            val = val.wrapping_mul(10).wrapping_add((bytes[*i] - b'0') as i64);
        }
        *i += 1;
    }
    let has_dot = *i < bytes.len() && bytes[*i] == b'.' && *i + 1 < bytes.len() && bytes[*i + 1].is_ascii_digit();
    let has_exp = is_exp_start(bytes, *i);
    if !has_dot && !has_exp {
        return Ok(Tok::Int(val));
    }
    if has_dot {
        *i += 1;
        while *i < bytes.len() && (bytes[*i].is_ascii_digit() || bytes[*i] == b'_') {
            *i += 1;
        }
    }
    if is_exp_start(bytes, *i) {
        *i += 1;
        if *i < bytes.len() && (bytes[*i] == b'+' || bytes[*i] == b'-') {
            *i += 1;
        }
        while *i < bytes.len() && (bytes[*i].is_ascii_digit() || bytes[*i] == b'_') {
            *i += 1;
        }
    }
    let raw = &src[start..*i];
    let cleaned: String = raw.chars().filter(|&c| c != '_').collect();
    let f = f64::from_str(&cleaned).map_err(|_| ())?;
    Ok(Tok::Float(f.to_bits()))
}

fn is_exp_start(bytes: &[u8], i: usize) -> bool {
    if i >= bytes.len() || (bytes[i] != b'e' && bytes[i] != b'E') {
        return false;
    }
    if i + 1 < bytes.len() && bytes[i + 1].is_ascii_digit() {
        return true;
    }
    if i + 2 < bytes.len() && (bytes[i + 1] == b'+' || bytes[i + 1] == b'-') && bytes[i + 2].is_ascii_digit() {
        return true;
    }
    false
}
