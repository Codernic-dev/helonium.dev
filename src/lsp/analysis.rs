// SPDX-License-Identifier: Apache-2.0

use crate::sema::HoleReport;
use crate::span::Diagnostic;
use crate::{verify_source_in_memory, VerifyOptions};

use super::completions::{builtin_hover_doc, v2_completions};

#[derive(Clone, Debug)]
pub struct LspDiagnostic {
    pub line: u32,
    pub character: u32,
    pub end_line: u32,
    pub end_char: u32,
    pub code: String,
    pub message: String,
}

pub fn byte_to_line_col(src: &str, byte_off: usize) -> (u32, u32) {
    let (mut line, mut col) = (0u32, 0u32);
    for (i, b) in src.bytes().enumerate() {
        if i >= byte_off {
            break;
        }
        if b == b'\n' {
            line += 1;
            col = 0;
        } else {
            col += 1;
        }
    }
    (line, col)
}

pub(super) fn format_diag_message(d: &Diagnostic, holes: &[HoleReport]) -> String {
    let mut msg = d.message.clone();
    if d.code == "E0901" {
        if let Some(sp) = d.labels.first().map(|l| l.span) {
            if let Some(h) = holes.iter().find(|h| h.span == sp) {
                if !h.in_scope.is_empty() {
                    let scope = h.in_scope.iter()
                        .map(|(n, ty)| format!("{n}: {ty}"))
                        .collect::<Vec<_>>()
                        .join(", ");
                    msg.push_str(&format!(" (in scope: {scope})"));
                }
            }
        }
    }
    if let Some(help) = &d.help {
        msg.push_str(&format!("\nhelp: {help}"));
    }
    msg
}

pub fn check_document(src: &str) -> Vec<LspDiagnostic> {
    let opts = VerifyOptions {
        run_oracles: true,
        lower_ir: false,
        run_unit_tests: false,
        ..VerifyOptions::default()
    };
    let rep = verify_source_in_memory(src, &opts);
    if rep.ok {
        return Vec::new();
    }
    rep.diagnostics.iter().filter(|d| d.code != "O203").map(|d| {
        let span = d.labels.first().map(|l| l.span).unwrap_or_default();
        let (line, col) = byte_to_line_col(src, span.start as usize);
        let (end_l, end_c) = byte_to_line_col(src, span.end as usize);
        LspDiagnostic {
            line,
            character: col,
            end_line: end_l.max(line),
            end_char: end_c.max(col + 1),
            code: d.code.to_string(),
            message: format_diag_message(d, &rep.holes),
        }
    }).collect()
}

pub fn find_word_at(src: &str, line: u32, character: u32) -> Option<String> {
    let l_str = src.lines().nth(line as usize)?;
    let bytes = l_str.as_bytes();
    let col = character as usize;
    if col >= bytes.len() {
        return None;
    }
    if !bytes[col].is_ascii_alphanumeric() && bytes[col] != b'_' {
        return None;
    }
    let mut start = col;
    while start > 0 && (bytes[start - 1].is_ascii_alphanumeric() || bytes[start - 1] == b'_') {
        start -= 1;
    }
    let mut end = col;
    while end < bytes.len() && (bytes[end].is_ascii_alphanumeric() || bytes[end] == b'_') {
        end += 1;
    }
    Some(l_str[start..end].to_string())
}

fn is_on_typed_hole(src: &str, line: u32, character: u32) -> bool {
    let Some(l_str) = src.lines().nth(line as usize) else {
        return false;
    };
    let b = l_str.as_bytes();
    let col = character as usize;
    (col + 1 < b.len() && b[col] == b'?' && b[col + 1] == b'?')
        || (col > 0 && col < b.len() && b[col - 1] == b'?' && b[col] == b'?')
}

fn decl_column(trimmed: &str, word: &str) -> Option<u32> {
    const PREFIXES: &[&str] = &[
        "pub fn ", "fn ", "pub struct ", "struct ", "pub enum ", "enum ",
        "pub port ", "port ", "pub service ", "service ", "pub mock ", "mock ",
    ];
    for pfx in PREFIXES {
        if let Some(rest) = trimmed.strip_prefix(pfx) {
            if let Some(tail) = rest.strip_prefix(word) {
                let next = tail.chars().next();
                if matches!(next, None | Some('(' | '<' | '{' | ' ' | '\t')) {
                    return Some(pfx.len() as u32);
                }
            }
        }
    }
    None
}

pub fn hover_at(src: &str, line: u32, character: u32) -> Option<String> {
    if is_on_typed_hole(src, line, character) {
        return Some("Typed Hole `??`: inspected by Sema (`E0901`) with expected type and in-scope bindings.".to_string());
    }
    let word = find_word_at(src, line, character)?;
    for l in src.lines() {
        let trimmed = l.trim();
        if decl_column(trimmed, &word).is_some() {
            return Some(format!("```helonium\n{trimmed}\n```"));
        }
    }
    if let Some(doc) = builtin_hover_doc(&word) {
        return Some(format!("**`{word}`** — {doc}"));
    }
    Some(format!("`{word}`"))
}

pub fn definition_at(uri: &str, src: &str, line: u32, character: u32) -> Option<(String, u32, u32)> {
    let word = find_word_at(src, line, character)?;
    for (idx, l) in src.lines().enumerate() {
        let trimmed = l.trim_start();
        let indent = (l.len() - trimmed.len()) as u32;
        if let Some(col) = decl_column(trimmed, &word) {
            return Some((uri.to_string(), idx as u32, indent + col));
        }
    }
    None
}

pub fn completions_at() -> Vec<&'static str> {
    v2_completions()
}
