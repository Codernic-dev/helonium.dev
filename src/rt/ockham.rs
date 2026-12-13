// SPDX-License-Identifier: Apache-2.0

use std::collections::HashMap;
use std::sync::{Mutex, OnceLock};

#[derive(Default)]
struct OckhamState {
    seen_blocks: HashMap<String, String>,
    raw_tokens: u64,
    compressed_tokens: u64,
    dedup_hits: u64,
}

static STATE: OnceLock<Mutex<OckhamState>> = OnceLock::new();

fn state() -> &'static Mutex<OckhamState> {
    STATE.get_or_init(|| Mutex::new(OckhamState::default()))
}

pub fn reset_tape() {
    let mut g = state().lock().unwrap_or_else(|e| e.into_inner());
    g.seen_blocks.clear();
    g.raw_tokens = 0;
    g.compressed_tokens = 0;
    g.dedup_hits = 0;
}

pub fn stats_json() -> String {
    let g = state().lock().unwrap_or_else(|e| e.into_inner());
    let saved = g.raw_tokens.saturating_sub(g.compressed_tokens);
    format!(
        "{{\"raw_tokens\":{},\"compressed_tokens\":{},\"saved_tokens\":{},\"dedup_hits\":{}}}",
        g.raw_tokens, g.compressed_tokens, saved, g.dedup_hits
    )
}

static FILLERS: &[&str] = &[
    "as an ai language model,",
    "as an ai language model",
    "please kindly",
    "kindly please",
    "in order to",
    "at this point in time",
    "for the purpose of",
];

fn strip_phrase_ci(text: &str, phrase: &str) -> String {
    let mut out = String::with_capacity(text.len());
    let mut rest = text;
    let plen = phrase.len();
    while !rest.is_empty() {
        if rest.len() >= plen && rest[..plen].eq_ignore_ascii_case(phrase) {
            rest = &rest[plen..];
        } else if let Some(ch) = rest.chars().next() {
            out.push(ch);
            rest = &rest[ch.len_utf8()..];
        } else {
            break;
        }
    }
    out
}

fn strip_fillers(input: &str) -> String {
    let mut cur = input.to_string();
    for &filler in FILLERS {
        cur = strip_phrase_ci(&cur, filler);
    }
    cur
}

fn compact_spacing(input: &str) -> String {
    let mut out = String::with_capacity(input.len());
    let (mut in_str, mut esc, mut prev) = (false, false, '\0');
    let mut chars = input.chars().peekable();
    while let Some(c) = chars.next() {
        if in_str {
            out.push(c);
            esc = if esc { false } else { c == '\\' };
            if !esc && c == '"' { in_str = false; }
            prev = c;
            continue;
        }
        if c == '"' {
            in_str = true;
            out.push(c);
            prev = c;
            continue;
        }
        if c == '\r' { continue; }
        if c == ' ' || c == '\t' {
            let next_delim = chars.peek().is_none_or(|&n| is_json_delim(n) || n.is_whitespace());
            let prev_delim = is_json_delim(prev) || prev == ' ' || prev == '\n' || prev == '\0';
            if prev_delim || next_delim { continue; }
            out.push(' ');
            prev = ' ';
        } else if c == '\n' {
            if prev != '\n' { out.push('\n'); prev = '\n'; }
        } else {
            out.push(c);
            prev = c;
        }
    }
    out
}

#[inline]
fn is_json_delim(c: char) -> bool {
    matches!(c, '{' | '}' | '[' | ']' | ':' | ',')
}

pub fn compress_prompt(input: &str) -> String {
    let stripped = strip_fillers(input);
    let compacted = compact_spacing(&stripped);
    let trimmed = compacted.trim().to_string();
    let raw = crate::rt::ai::estimate_tokens(input).max(0) as u64;
    let comp = crate::rt::ai::estimate_tokens(&trimmed).max(0) as u64;
    let mut g = state().lock().unwrap_or_else(|e| e.into_inner());
    g.raw_tokens += raw;
    g.compressed_tokens += comp;
    trimmed
}

pub fn tape_push_chunk(chunk: &str) -> String {
    let h = crate::blake3::hash_hex_short(chunk.as_bytes());
    let mut g = state().lock().unwrap_or_else(|e| e.into_inner());
    if chunk.len() >= 48 && g.seen_blocks.contains_key(&h) {
        g.dedup_hits += 1;
        let raw = crate::rt::ai::estimate_tokens(chunk).max(0) as u64;
        let ref_str = format!("@ref:{}", h);
        let ref_tok = crate::rt::ai::estimate_tokens(&ref_str).max(0) as u64;
        g.raw_tokens += raw;
        g.compressed_tokens += ref_tok;
        ref_str
    } else {
        if chunk.len() >= 48 {
            g.seen_blocks.insert(h, chunk.to_string());
        }
        drop(g);
        compress_prompt(chunk)
    }
}

pub fn fit_budget(input: &str, max_tokens: usize) -> String {
    let comp = compress_prompt(input);
    let est = crate::rt::ai::estimate_tokens(&comp).max(0) as usize;
    if est <= max_tokens || max_tokens == 0 {
        return comp;
    }
    const MARKER: &str = "\n...[ockham-trimmed]...\n";
    let marker_tok = crate::rt::ai::estimate_tokens(MARKER).max(0) as usize;
    if max_tokens <= marker_tok {
        return MARKER.to_string();
    }
    let total_chars = comp.chars().count();
    let mut avail = (total_chars * (max_tokens - marker_tok)) / est;
    while avail > 0 {
        let head_cnt = (avail * 65) / 100;
        let tail_cnt = avail.saturating_sub(head_cnt);
        let head_end = comp.char_indices().nth(head_cnt).map_or(comp.len(), |(i, _)| i);
        let tail_start = if tail_cnt == 0 {
            comp.len()
        } else {
            comp.char_indices().rev().nth(tail_cnt - 1).map_or(0, |(i, _)| i)
        };
        let candidate = format!("{}{}{}", &comp[..head_end], MARKER, &comp[tail_start..]);
        if crate::rt::ai::estimate_tokens(&candidate) as usize <= max_tokens || avail <= 1 {
            return candidate;
        }
        avail = (avail * 9) / 10;
    }
    comp
}
