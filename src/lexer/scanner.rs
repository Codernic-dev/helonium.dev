// SPDX-License-Identifier: Apache-2.0

use crate::intern::Interner;
use crate::span::{Diagnostic, Span};
use super::literals::{scan_ident, scan_number, scan_string, skip_block_comment};
use super::token::{Tok, TokenStream};

pub fn lex(src: &str, interner: &mut Interner) -> Result<TokenStream, Vec<Diagnostic>> {
    lex_with_offset(src, 0, interner)
}

pub fn lex_with_offset(
    src: &str,
    base_offset: u32,
    interner: &mut Interner,
) -> Result<TokenStream, Vec<Diagnostic>> {
    let bytes = src.as_bytes();
    let len = bytes.len();
    let mut kinds = Vec::with_capacity(len / 4 + 16);
    let mut spans = Vec::with_capacity(len / 4 + 16);
    let mut diags = Vec::new();
    let mut i = 0usize;

    while i < len {
        if skip_whitespace_and_comments(bytes, &mut i, base_offset, &mut diags) {
            continue;
        }
        if i >= len {
            break;
        }
        lex_token_step(src, bytes, &mut i, base_offset, interner, &mut kinds, &mut spans, &mut diags);
    }

    kinds.push(Tok::Eof);
    spans.push(Span::new(base_offset + len as u32, base_offset + len as u32));

    if diags.is_empty() {
        Ok(TokenStream { kinds, spans })
    } else {
        Err(diags)
    }
}

fn skip_whitespace_and_comments(
    bytes: &[u8],
    i: &mut usize,
    base_offset: u32,
    diags: &mut Vec<Diagnostic>,
) -> bool {
    let len = bytes.len();
    let b = bytes[*i];
    if b == b' ' || b == b'\n' || b == b'\r' || b == b'\t' {
        *i += 1;
        return true;
    }
    if b == b'/' && *i + 1 < len {
        if bytes[*i + 1] == b'/' {
            *i += 2;
            while *i < len && bytes[*i] != b'\n' {
                *i += 1;
            }
            return true;
        }
        if bytes[*i + 1] == b'*' {
            return skip_block_comment(bytes, i, base_offset, diags);
        }
    }
    false
}

fn lex_token_step(
    src: &str,
    bytes: &[u8],
    i: &mut usize,
    base_offset: u32,
    interner: &mut Interner,
    kinds: &mut Vec<Tok>,
    spans: &mut Vec<Span>,
    diags: &mut Vec<Diagnostic>,
) {
    let start = *i as u32;
    let b = bytes[*i];
    if b.is_ascii_alphabetic() || b == b'_' {
        let tok = scan_ident(src, bytes, i, interner);
        kinds.push(tok);
        spans.push(Span::new(base_offset + start, base_offset + *i as u32));
        return;
    }
    if b.is_ascii_digit() {
        lex_num(src, bytes, i, base_offset, start, kinds, spans, diags);
        return;
    }
    if b == b'"' {
        lex_str(src, bytes, i, base_offset, start, interner, kinds, spans, diags);
        return;
    }
    lex_punct(src, bytes, i, base_offset, start, kinds, spans, diags);
}

fn lex_num(
    src: &str,
    bytes: &[u8],
    i: &mut usize,
    base_offset: u32,
    start: u32,
    kinds: &mut Vec<Tok>,
    spans: &mut Vec<Span>,
    diags: &mut Vec<Diagnostic>,
) {
    match scan_number(src, bytes, i, start as usize) {
        Ok(tok) => {
            kinds.push(tok);
            spans.push(Span::new(base_offset + start, base_offset + *i as u32));
        }
        Err(()) => {
            let sp = Span::new(base_offset + start, base_offset + *i as u32);
            diags.push(Diagnostic::error("E0002", sp, "expected hexadecimal digits after '0x'"));
            kinds.push(Tok::Int(0));
            spans.push(sp);
        }
    }
}

fn lex_str(
    src: &str,
    bytes: &[u8],
    i: &mut usize,
    base_offset: u32,
    start: u32,
    interner: &mut Interner,
    kinds: &mut Vec<Tok>,
    spans: &mut Vec<Span>,
    diags: &mut Vec<Diagnostic>,
) {
    let sp = Span::new(base_offset + start, base_offset + *i as u32);
    match scan_string(src, bytes, i, interner) {
        Ok(sym) => {
            kinds.push(Tok::Str(sym));
            spans.push(Span::new(base_offset + start, base_offset + *i as u32));
        }
        Err(()) => {
            let err_sp = Span::new(base_offset + start, base_offset + *i as u32);
            diags.push(Diagnostic::error("E0003", err_sp, "unterminated string literal"));
            kinds.push(Tok::Str(interner.intern("")));
            spans.push(sp);
        }
    }
}

fn lex_punct(
    src: &str,
    bytes: &[u8],
    i: &mut usize,
    base_offset: u32,
    start: u32,
    kinds: &mut Vec<Tok>,
    spans: &mut Vec<Span>,
    diags: &mut Vec<Diagnostic>,
) {
    let next = if *i + 1 < bytes.len() { bytes[*i + 1] } else { 0 };
    if let Some((tok, adv)) = Tok::match_punct(bytes[*i], next) {
        *i += adv;
        kinds.push(tok);
        spans.push(Span::new(base_offset + start, base_offset + *i as u32));
    } else {
        let ch = src[*i..].chars().next().unwrap_or('?');
        let adv = ch.len_utf8();
        let sp = Span::new(base_offset + start, base_offset + (*i + adv) as u32);
        diags.push(Diagnostic::error("E0004", sp, format!("unexpected character '{}'", ch)));
        *i += adv;
    }
}
