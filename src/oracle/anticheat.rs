// SPDX-License-Identifier: Apache-2.0

use crate::ast::ModId;
use crate::loader::LoadedProject;
use crate::span::{Diagnostic, FileRole, Span};

pub(super) fn role_for_mod(project: &LoadedProject, mod_id: ModId) -> FileRole {
    project.source_map.files.get(mod_id.0 as usize).map(|f| f.role).unwrap_or(FileRole::Prod)
}

pub(super) fn file_name_for_mod(project: &LoadedProject, mod_id: ModId) -> &str {
    project.source_map.files.get(mod_id.0 as usize).map(|f| f.sf.name.as_str()).unwrap_or("<module>")
}

pub(super) fn has_mock_like_prefix(ident: &str) -> bool {
    let lower = ident.to_ascii_lowercase();
    let prefixes = ["mock", "fake", "dummy", "stub"];
    for p in prefixes {
        if lower == p {
            return true;
        }
        if let Some(rest) = ident.strip_prefix(p) {
            if rest.starts_with('_') {
                return true;
            }
        }
        let cap = match p {
            "mock" => "Mock",
            "fake" => "Fake",
            "dummy" => "Dummy",
            "stub" => "Stub",
            _ => unreachable!(),
        };
        if let Some(rest) = ident.strip_prefix(cap) {
            if rest.chars().next().is_some_and(|c| c.is_ascii_uppercase() || c == '_') {
                return true;
            }
        }
    }
    false
}

pub(super) fn scan_raw_comments_for_anticheat_and_vaporware(
    src: &str,
    base_offset: u32,
    role: FileRole,
    diags: &mut Vec<Diagnostic>,
) {
    let bytes = src.as_bytes();
    let mut i = 0usize;
    let mut in_str = false;

    while i < bytes.len() {
        if in_str {
            if bytes[i] == b'\\' {
                i += 2;
            } else {
                if bytes[i] == b'"' {
                    in_str = false;
                }
                i += 1;
            }
            continue;
        }

        if bytes[i] == b'"' {
            in_str = true;
            i += 1;
            continue;
        }

        if bytes[i] == b'/' && i + 1 < bytes.len() && bytes[i + 1] == b'/' {
            i = handle_comment_at(src, base_offset, role, i, bytes, diags);
            continue;
        }

        i += 1;
    }
}

fn handle_comment_at(
    src: &str,
    base_offset: u32,
    role: FileRole,
    c_start: usize,
    bytes: &[u8],
    diags: &mut Vec<Diagnostic>,
) -> usize {
    let mut i = c_start + 2;
    while i < bytes.len() && bytes[i] != b'\n' {
        i += 1;
    }
    let comment = &src[c_start..i];
    let lower = comment.to_ascii_lowercase();
    let sp = Span::new(base_offset + c_start as u32, base_offset + i as u32);
    check_comment_cheat(&lower, sp, diags);
    check_comment_vaporware(&lower, role, sp, diags);
    i
}

fn check_comment_cheat(lower: &str, sp: Span, diags: &mut Vec<Diagnostic>) {
    let cheats = [
        "nolint",
        "noqa",
        "eslint-disable",
        "oracle-disable",
        "oracle-ignore",
        "@ts-ignore",
        "#[allow",
        "#[ignore",
    ];
    for cheat in cheats {
        if lower.contains(cheat) {
            diags.push(
                Diagnostic::error(
                    "O101",
                    sp,
                    format!("Oracle Anti-Cheat Violation: suppression directive `{cheat}` in comment is forbidden"),
                )
                .with_help("fix the underlying quality or architectural issue instead of suppressing Oracles"),
            );
            break;
        }
    }
}

fn check_comment_vaporware(lower: &str, role: FileRole, sp: Span, diags: &mut Vec<Diagnostic>) {
    let markers: &[&str] = if matches!(role, FileRole::Prod | FileRole::Domain) || role.is_ui() {
        &[
            "todo",
            "fixme",
            "xxx",
            "hack",
            "stub",
            "placeholder",
            "unimplemented",
            "vaporware",
        ]
    } else {
        &["todo", "fixme", "xxx", "placeholder", "unimplemented", "vaporware"]
    };
    if let Some(found) = find_standalone_word(lower, markers) {
        diags.push(
            Diagnostic::error(
                "O201",
                sp,
                format!(
                    "Oracle Anti-Vaporware Violation: unfinished `{}` marker found in comment",
                    found.to_ascii_uppercase()
                ),
            )
            .with_help("complete all implementation work before compiling; deferred markers are rejected"),
        );
    } else if lower.contains("not implemented") || lower.contains("coming soon") {
        diags.push(Diagnostic::error(
            "O201",
            sp,
            "Oracle Anti-Vaporware Violation: unfinished `not implemented` / `coming soon` marker in comment",
        ));
    }
}

fn find_standalone_word<'a>(haystack_lower: &str, words: &[&'a str]) -> Option<&'a str> {
    let tokens: Vec<&str> = haystack_lower
        .split(|c: char| !c.is_ascii_alphanumeric() && c != '_')
        .filter(|s| !s.is_empty())
        .collect();
    words.iter().copied().find(|&w| tokens.contains(&w))
}
