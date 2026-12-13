// SPDX-License-Identifier: Apache-2.0

use super::regex_parse::{compile_regex, Inst};
use crate::rt::ffi::{read_arg, slice_to_str, write_ret};
use crate::rt::store::{alloc_rt_str, create_str_vec};
use crate::rt::RtOp;

fn char_matches(inst: &Inst, c: char) -> bool {
    match inst {
        Inst::Char(expected) => *expected == c,
        Inst::Any => c != '\n',
        Inst::Digit => c.is_ascii_digit(),
        Inst::Word => c.is_ascii_alphanumeric() || c == '_',
        Inst::Space => c.is_ascii_whitespace(),
        Inst::Class(ranges, negated) => {
            let hit = ranges.iter().any(|(lo, hi)| c >= *lo && c <= *hi);
            if *negated { !hit } else { hit }
        }
        _ => false,
    }
}

fn add_thread(
    pc: usize,
    insts: &[Inst],
    text_len: usize,
    pos: usize,
    out: &mut Vec<usize>,
    visited: &mut [bool],
) {
    if pc >= insts.len() || visited.get(pc).copied().unwrap_or(true) { return; }
    visited[pc] = true;
    match &insts[pc] {
        Inst::Split(t1, t2) => {
            let (t1, t2) = (*t1, *t2);
            add_thread(t1, insts, text_len, pos, out, visited);
            add_thread(t2, insts, text_len, pos, out, visited);
        }
        Inst::Jump(target) => add_thread(*target, insts, text_len, pos, out, visited),
        Inst::Start => if pos == 0 { add_thread(pc + 1, insts, text_len, pos, out, visited); },
        Inst::End => if pos == text_len { add_thread(pc + 1, insts, text_len, pos, out, visited); },
        _ => out.push(pc),
    }
}

fn run_nfa(insts: &[Inst], text: &str, start_pos: usize) -> Option<usize> {
    let text_len = text.len();
    let mut curr = Vec::with_capacity(insts.len());
    let mut visited = vec![false; insts.len()];
    add_thread(0, insts, text_len, start_pos, &mut curr, &mut visited);
    let mut matched_len = None;
    if curr.iter().any(|&pc| matches!(insts.get(pc), Some(Inst::Match))) { matched_len = Some(0); }
    let mut next = Vec::with_capacity(insts.len());
    for (rel_offset, ch) in text[start_pos..].char_indices() {
        let step_cost = 1 + (curr.len() as i64 / 4);
        if crate::rt::plugin_sandbox::tick_fuel(step_cost) == 0 { return None; }
        let abs_pos = start_pos + rel_offset + ch.len_utf8();
        next.clear();
        visited.fill(false);
        for &pc in &curr {
            if insts.get(pc).is_some_and(|inst| char_matches(inst, ch)) {
                add_thread(pc + 1, insts, text_len, abs_pos, &mut next, &mut visited);
            }
        }
        curr.clear();
        curr.extend_from_slice(&next);
        if curr.iter().any(|&pc| matches!(insts.get(pc), Some(Inst::Match))) {
            matched_len = Some(rel_offset + ch.len_utf8());
        }
        if curr.is_empty() { break; }
    }
    matched_len
}

pub fn is_match(pat: &str, text: &str) -> bool {
    let insts = compile_regex(pat);
    if pat.starts_with('^') { return run_nfa(&insts, text, 0).is_some(); }
    for (i, _) in text.char_indices() {
        if crate::rt::plugin_sandbox::tick_fuel(1) == 0 { return false; }
        if run_nfa(&insts, text, i).is_some() { return true; }
    }
    !crate::rt::plugin_sandbox::is_trapped() && run_nfa(&insts, text, text.len()).is_some()
}

pub fn find(pat: &str, text: &str) -> String {
    let insts = compile_regex(pat);
    if pat.starts_with('^') {
        return run_nfa(&insts, text, 0).map(|len| text[..len].to_string()).unwrap_or_default();
    }
    for (i, _) in text.char_indices() {
        if crate::rt::plugin_sandbox::tick_fuel(1) == 0 { return String::new(); }
        if let Some(len) = run_nfa(&insts, text, i) { return text[i..i + len].to_string(); }
    }
    run_nfa(&insts, text, text.len()).map(|l| text[text.len()..text.len() + l].to_string()).unwrap_or_default()
}

pub fn find_all(pat: &str, text: &str) -> Vec<String> {
    let insts = compile_regex(pat);
    let mut out = Vec::new();
    let mut pos = 0;
    while pos <= text.len() {
        if crate::rt::plugin_sandbox::tick_fuel(1) == 0 { break; }
        let mut matched = None;
        let sub = &text[pos..];
        for (rel, _) in sub.char_indices() {
            if crate::rt::plugin_sandbox::is_trapped() { break; }
            let start = pos + rel;
            if let Some(len) = run_nfa(&insts, text, start) {
                matched = Some((start, len));
                break;
            }
        }
        if matched.is_none() && pos == text.len() {
            if let Some(len) = run_nfa(&insts, text, pos) {
                matched = Some((pos, len));
            }
        }
        if let Some((start, len)) = matched {
            out.push(text[start..start + len].to_string());
            pos = if len == 0 { start + 1 } else { start + len };
            if pat.starts_with('^') { break; }
        } else { break; }
    }
    out
}

pub fn replace_all(pat: &str, text: &str, repl: &str) -> String {
    let insts = compile_regex(pat);
    let mut out = String::with_capacity(text.len());
    let mut last_end = 0;
    let mut pos = 0;
    while pos <= text.len() {
        if crate::rt::plugin_sandbox::tick_fuel(1) == 0 { break; }
        let mut matched = None;
        let sub = &text[pos..];
        for (rel, _) in sub.char_indices() {
            if crate::rt::plugin_sandbox::is_trapped() { break; }
            let start = pos + rel;
            if let Some(len) = run_nfa(&insts, text, start) {
                matched = Some((start, len));
                break;
            }
        }
        if matched.is_none() && pos == text.len() {
            if let Some(len) = run_nfa(&insts, text, pos) {
                matched = Some((pos, len));
            }
        }
        if let Some((start, len)) = matched {
            out.push_str(&text[last_end..start]);
            out.push_str(repl);
            last_end = start + len;
            pos = if len == 0 { start + 1 } else { start + len };
            if pat.starts_with('^') { break; }
        } else { break; }
    }
    out.push_str(&text[last_end..]);
    out
}

fn put_str_ret(rets_ptr: usize, s: String) -> u64 {
    let (p, l) = alloc_rt_str(s);
    write_ret(rets_ptr, 0, p);
    write_ret(rets_ptr, 1, l);
    0
}

pub fn dispatch(op: u64, args_ptr: usize, rets_ptr: usize) -> u64 {
    let a = |i: usize| read_arg(args_ptr, i);
    match op {
        x if x == RtOp::RegexIsMatch as u64 => {
            let (pat, text) = (slice_to_str(a(0), a(1)), slice_to_str(a(2), a(3)));
            u64::from(is_match(pat, text))
        }
        x if x == RtOp::RegexFind as u64 => {
            let (pat, text) = (slice_to_str(a(0), a(1)), slice_to_str(a(2), a(3)));
            put_str_ret(rets_ptr, find(pat, text))
        }
        x if x == RtOp::RegexFindAll as u64 => {
            let (pat, text) = (slice_to_str(a(0), a(1)), slice_to_str(a(2), a(3)));
            create_str_vec(find_all(pat, text))
        }
        x if x == RtOp::RegexReplaceAll as u64 => {
            let pat = slice_to_str(a(0), a(1));
            let (text, repl) = (slice_to_str(a(2), a(3)), slice_to_str(a(4), a(5)));
            put_str_ret(rets_ptr, replace_all(pat, text, repl))
        }
        _ => 0,
    }
}
