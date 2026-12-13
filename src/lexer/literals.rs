// SPDX-License-Identifier: Apache-2.0

use crate::intern::{Interner, Sym};
use super::token::Tok;

pub(crate) fn scan_ident(
    src: &str,
    bytes: &[u8],
    i: &mut usize,
    interner: &mut Interner,
) -> Tok {
    let start = *i;
    *i += 1;
    while *i < bytes.len() && (bytes[*i].is_ascii_alphanumeric() || bytes[*i] == b'_') {
        *i += 1;
    }
    let word = &src[start..*i];
    match_keyword(word, interner)
}

fn match_keyword(word: &str, interner: &mut Interner) -> Tok {
    match word {
        "pub" => Tok::KwPub,
        "mod" => Tok::KwMod,
        "use" => Tok::KwUse,
        "for" => Tok::KwFor,
        "fn" => Tok::KwFn,
        "impl" => Tok::KwImpl,
        "let" => Tok::KwLet,
        "mut" => Tok::KwMut,
        "struct" => Tok::KwStruct,
        "enum" => Tok::KwEnum,
        "match" => Tok::KwMatch,
        "if" => Tok::KwIf,
        "else" => Tok::KwElse,
        "while" => Tok::KwWhile,
        "loop" => Tok::KwLoop,
        "break" => Tok::KwBreak,
        "continue" => Tok::KwContinue,
        "return" => Tok::KwReturn,
        "true" => Tok::KwTrue,
        "false" => Tok::KwFalse,
        _ => Tok::Ident(interner.intern(word)),
    }
}

pub(crate) use super::numbers::scan_number;

pub(crate) fn scan_string(
    src: &str,
    bytes: &[u8],
    i: &mut usize,
    interner: &mut Interner,
) -> Result<Sym, ()> {
    *i += 1;
    let mut buf = String::new();
    let mut closed = false;
    while *i < bytes.len() {
        let c = bytes[*i];
        if c == b'"' {
            *i += 1;
            closed = true;
            break;
        }
        if c == b'\\' {
            push_escaped_char(bytes, i, &mut buf);
        } else {
            let Some(ch) = src[*i..].chars().next() else {
                break;
            };
            buf.push(ch);
            *i += ch.len_utf8();
        }
    }
    let sym = interner.intern(&buf);
    if closed {
        Ok(sym)
    } else {
        Err(())
    }
}

fn push_escaped_char(bytes: &[u8], i: &mut usize, buf: &mut String) {
    *i += 1;
    if *i >= bytes.len() {
        return;
    }
    match bytes[*i] {
        b'n' => buf.push('\n'),
        b'r' => buf.push('\r'),
        b't' => buf.push('\t'),
        b'\\' => buf.push('\\'),
        b'"' => buf.push('"'),
        b'0' => buf.push('\0'),
        other => buf.push(other as char),
    }
    *i += 1;
}

pub(crate) fn skip_block_comment(
    bytes: &[u8],
    i: &mut usize,
    base_offset: u32,
    diags: &mut Vec<crate::span::Diagnostic>,
) -> bool {
    let start = *i as u32;
    *i += 2;
    let mut depth = 1u32;
    let len = bytes.len();
    while *i + 1 < len && depth > 0 {
        if bytes[*i] == b'/' && bytes[*i + 1] == b'*' {
            depth += 1;
            *i += 2;
        } else if bytes[*i] == b'*' && bytes[*i + 1] == b'/' {
            depth -= 1;
            *i += 2;
        } else {
            *i += 1;
        }
    }
    if depth > 0 {
        let sp = crate::span::Span::new(base_offset + start, base_offset + len as u32);
        diags.push(crate::span::Diagnostic::error("E0001", sp, "unterminated block comment"));
        *i = len;
    }
    true
}
