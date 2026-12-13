// SPDX-License-Identifier: Apache-2.0

use std::io::{Read, Write};
use std::time::Duration;

use super::request_full::build_headers_from_json;
use super::sse::{sse_is_open, sse_send};
use super::tls::{parse_http_url, TransportStream};
use crate::rt::json::{parse_json_str, JsonVal};

struct ChunkFeed { raw: Vec<u8>, chunked: bool, rem: usize, skip_crlf: bool, eof: bool }

impl ChunkFeed {
    fn drain_into(&mut self, sse_buf: &mut Vec<u8>) {
        if !self.chunked { sse_buf.append(&mut self.raw); return; }
        loop {
            if self.skip_crlf {
                if self.raw.len() < 2 { break; }
                self.raw.drain(..2);
                self.skip_crlf = false;
            }
            if self.rem == 0 {
                let Some(pos) = self.raw.windows(2).position(|w| w == b"\r\n") else { break; };
                let line = String::from_utf8_lossy(&self.raw[..pos]);
                let Ok(sz) = usize::from_str_radix(line.split(';').next().unwrap_or("").trim(), 16) else { self.eof = true; break; };
                self.raw.drain(..pos + 2);
                if sz == 0 { self.eof = true; break; }
                self.rem = sz;
            }
            let take = self.rem.min(self.raw.len());
            if take == 0 { break; }
            sse_buf.extend_from_slice(&self.raw[..take]);
            self.raw.drain(..take);
            self.rem -= take;
            if self.rem == 0 { self.skip_crlf = true; }
        }
    }
}

struct StreamAcc { reply: String, thought: String, prompt_tokens: i64, completion_tokens: i64, error: String, done: bool }

fn json_quote_str(s: &str) -> String {
    let mut out = String::with_capacity(s.len() + 8);
    out.push('"');
    for ch in s.chars() {
        match ch {
            '"' => out.push_str("\\\""),
            '\\' => out.push_str("\\\\"),
            '\n' => out.push_str("\\n"),
            '\r' => out.push_str("\\r"),
            '\t' => out.push_str("\\t"),
            c if (c as u32) < 0x20 => out.push(' '),
            c => out.push(c),
        }
    }
    out.push('"');
    out
}

fn next_sse_sep(buf: &[u8]) -> Option<(usize, usize)> {
    match (buf.windows(2).position(|w| w == b"\n\n"), buf.windows(4).position(|w| w == b"\r\n\r\n")) {
        (Some(a), Some(b)) => Some(if a <= b { (a, 2) } else { (b, 4) }),
        (Some(a), None) => Some((a, 2)),
        (None, Some(b)) => Some((b, 4)),
        (None, None) => None,
    }
}

fn parse_sse_block(raw: &str) -> (String, String) {
    let mut ev = String::new();
    let mut data = Vec::<&str>::new();
    for line in raw.split('\n').map(|l| l.trim_end_matches('\r')) {
        if let Some(r) = line.strip_prefix("event:") { ev = r.trim().to_string(); }
        else if let Some(r) = line.strip_prefix("data:") { data.push(r.strip_prefix(' ').unwrap_or(r)); }
    }
    (ev, data.join("\n"))
}

fn record_sse_frame(sh: u64, ev: &str, data: &str, acc: &mut StreamAcc) -> bool {
    if ev.is_empty() && data.is_empty() { return true; }
    if data == "[DONE]" { acc.done = true; return false; }
    if let Some(JsonVal::Object(pairs)) = parse_json_str(data) {
        if ev == "error" {
            for (k, v) in &pairs { if k == "message" { if let JsonVal::Str(s) = v { acc.error = s.clone(); } } }
            return sse_send(sh, ev, data);
        }
        if ev == "usage" {
            for (k, v) in &pairs {
                if k == "prompt_tokens" { if let JsonVal::Int(n) = v { acc.prompt_tokens = *n; } }
                if k == "completion_tokens" { if let JsonVal::Int(n) = v { acc.completion_tokens = *n; } }
            }
            return sse_send(sh, ev, data);
        }
        if ev.is_empty() {
            let (mut delta, mut is_th, mut is_done) = (String::new(), false, false);
            for (k, v) in pairs {
                match (k.as_str(), v) {
                    ("delta", JsonVal::Str(s)) => delta = s,
                    ("is_thought", JsonVal::Bool(b)) => is_th = b,
                    ("done", JsonVal::Bool(b)) => is_done = b,
                    _ => {}
                }
            }
            if is_th { acc.thought.push_str(&delta); } else { acc.reply.push_str(&delta); }
            if is_done { return true; }
        }
    }
    sse_send(sh, ev, data)
}

fn read_http_head(stream: &mut TransportStream) -> Option<(i64, bool, Vec<u8>)> {
    let (mut raw, mut buf) = (Vec::with_capacity(1024), [0u8; 2048]);
    let split = loop {
        match stream.read(&mut buf) { Ok(0) | Err(_) => return None, Ok(n) => raw.extend_from_slice(&buf[..n]) }
        if let Some(pos) = raw.windows(4).position(|w| w == b"\r\n\r\n") { break pos; }
        if raw.len() > 65536 { return None; }
    };
    let hdr = String::from_utf8_lossy(&raw[..split]).into_owned();
    let st = hdr.lines().next().and_then(|l| l.split_whitespace().nth(1)).and_then(|c| c.parse::<i64>().ok()).unwrap_or(200);
    let chunked = hdr.lines().any(|l| l.split_once(':').is_some_and(|(k, v)| k.trim().eq_ignore_ascii_case("transfer-encoding") && v.to_ascii_lowercase().contains("chunked")));
    Some((st, chunked, raw.split_off(split + 4)))
}

fn err_summary(status: i64, msg: &str) -> String {
    format!("{{\"ok\":false,\"status\":{status},\"error\":{}}}", json_quote_str(msg))
}

fn read_http_err_body(stream: &mut TransportStream, feed: &mut ChunkFeed, status: i64) -> String {
    let (mut eb, mut b) = (Vec::new(), [0u8; 2048]);
    feed.drain_into(&mut eb);
    while eb.len() < 32768 && !feed.eof {
        match stream.read(&mut b) { Ok(0) | Err(_) => break, Ok(n) => { feed.raw.extend_from_slice(&b[..n]); feed.drain_into(&mut eb); } }
    }
    err_summary(status, &String::from_utf8_lossy(&eb))
}

pub fn pipe_sse_post(sh: u64, url: &str, hdrs_json: &str, body: &str, timeout_ms: i64) -> String {
    let (use_tls, addr, host, path) = parse_http_url(url);
    let dur = Duration::from_millis(if timeout_ms > 0 { timeout_ms as u64 } else { 120_000 });
    let Ok(mut stream) = TransportStream::connect(&addr, &host, use_tls, dur) else { return err_summary(503, "Failed to connect to AI stream upstream"); };
    let mut hdrs = String::new();
    build_headers_from_json("POST", &mut hdrs, hdrs_json, body);
    let req = format!("POST {path} HTTP/1.1\r\nHost: {host}\r\n{hdrs}Accept: text/event-stream\r\nConnection: close\r\n\r\n{body}");
    if stream.write_all(req.as_bytes()).is_err() || stream.flush().is_err() { return err_summary(502, "Failed writing stream request"); }
    let Some((status, chunked, rest)) = read_http_head(&mut stream) else { return err_summary(502, "Invalid HTTP response from AI upstream"); };
    let mut feed = ChunkFeed { raw: rest, chunked, rem: 0, skip_crlf: false, eof: false };
    if !(200..300).contains(&status) { return read_http_err_body(&mut stream, &mut feed, status); }
    let (mut sse_buf, mut tmp) = (Vec::<u8>::with_capacity(4096), [0u8; 2048]);
    let mut acc = StreamAcc { reply: String::new(), thought: String::new(), prompt_tokens: 0, completion_tokens: 0, error: String::new(), done: false };
    while sse_is_open(sh) && !acc.done {
        feed.drain_into(&mut sse_buf);
        while let Some((sep, sep_len)) = next_sse_sep(&sse_buf) {
            let block = String::from_utf8_lossy(&sse_buf[..sep]).into_owned();
            sse_buf.drain(..sep + sep_len);
            let (ev, dt) = parse_sse_block(&block);
            if !record_sse_frame(sh, &ev, &dt, &mut acc) { break; }
        }
        if acc.done || feed.eof || !sse_is_open(sh) { break; }
        match stream.read(&mut tmp) { Ok(0) | Err(_) => break, Ok(n) => feed.raw.extend_from_slice(&tmp[..n]) }
    }
    let total = acc.prompt_tokens + acc.completion_tokens;
    format!(
        "{{\"ok\":true,\"status\":200,\"reply\":{},\"thought\":{},\"prompt_tokens\":{},\"completion_tokens\":{},\"total_tokens\":{},\"error\":{}}}",
        json_quote_str(&acc.reply), json_quote_str(&acc.thought), acc.prompt_tokens, acc.completion_tokens, total, json_quote_str(&acc.error)
    )
}
