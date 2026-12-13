// SPDX-License-Identifier: Apache-2.0

use std::collections::HashMap;
use std::io::{BufRead, BufReader, ErrorKind, Read};
use std::net::TcpStream;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::{Duration, Instant};

use super::resp_fmt::{
    format_resp_header_with_extra, read_chunked_req_body, write_coalesced_bytes, write_tcp_response,
};

pub struct ReqInstance {
    pub stream: TcpStream,
    pub method: String,
    pub path: String,
    pub query: HashMap<String, String>,
    pub headers: HashMap<String, String>,
    pub body: String,
    pub body_bytes: Vec<u8>,
    pub resp_headers: Vec<(String, String)>,
    pub keep_alive: bool,
    pub tls: Option<std::sync::Arc<super::tls_sys::SslHandle>>,
}

fn read_line_idle(
    reader: &mut BufReader<TcpStream>,
    line: &mut String,
    stop: Option<&AtomicBool>,
) -> Option<usize> {
    let deadline = Instant::now() + Duration::from_secs(5);
    loop {
        if stop.is_some_and(|s| s.load(Ordering::Acquire)) { break None; }
        match reader.read_line(line) {
            Ok(n) => break Some(n),
            Err(ref e) if matches!(e.kind(), ErrorKind::WouldBlock | ErrorKind::TimedOut) => {
                if !line.is_empty() || Instant::now() >= deadline { break None; }
            }
            Err(_) => break None,
        }
    }
}

fn parse_request_line(
    reader: &mut BufReader<TcpStream>,
    stop: Option<&AtomicBool>,
) -> Option<(String, String, HashMap<String, String>, bool)> {
    let mut req_line = String::new();
    if read_line_idle(reader, &mut req_line, stop)? == 0 {
        return None;
    }
    let mut parts = req_line.split_whitespace();
    let method = parts.next()?.to_string();
    let raw_target = parts.next().unwrap_or("/");
    let is_http11 = parts.next().unwrap_or("HTTP/1.1").eq_ignore_ascii_case("HTTP/1.1");
    let (path, query) = if let Some((p, q)) = raw_target.split_once('?') {
        (p.to_string(), parse_query_params(q))
    } else {
        (raw_target.to_string(), HashMap::new())
    };
    Some((method, path, query, is_http11))
}

fn read_headers(
    reader: &mut BufReader<TcpStream>,
) -> Option<(HashMap<String, String>, usize)> {
    let mut headers = HashMap::new();
    let mut content_len = 0usize;
    loop {
        let mut line = String::new();
        if reader.read_line(&mut line).ok()? == 0 {
            break;
        }
        let trimmed = line.trim_end_matches(&['\r', '\n'][..]);
        if trimmed.is_empty() {
            break;
        }
        if let Some((k, v)) = trimmed.split_once(':') {
            let key = k.trim().to_ascii_lowercase();
            let val = v.trim().to_string();
            if key == "content-length" {
                content_len = val.parse().unwrap_or(0);
            }
            headers.insert(key, val);
        }
    }
    Some((headers, content_len))
}

fn read_body_bytes(reader: &mut BufReader<TcpStream>, headers: &HashMap<String, String>, content_len: usize) -> Vec<u8> {
    let is_chunked = headers.get("transfer-encoding").is_some_and(|v| v.to_ascii_lowercase().contains("chunked"));
    if is_chunked {
        return read_chunked_req_body(reader);
    }
    if content_len == 0 || content_len > 16 * 1024 * 1024 {
        return Vec::new();
    }
    let mut buf = vec![0u8; content_len];
    if reader.read_exact(&mut buf).is_ok() { buf } else { Vec::new() }
}

fn should_keep_alive(is_http11: bool, headers: &HashMap<String, String>) -> bool {
    let conn = headers.get("connection").map(String::as_str).unwrap_or("");
    let has_tok = |t: &str| conn.split(',').any(|p| p.trim().eq_ignore_ascii_case(t));
    if is_http11 { !has_tok("close") } else { has_tok("keep-alive") }
}

pub fn parse_next_http(
    reader: &mut BufReader<TcpStream>,
    stream: &TcpStream,
    allow_keep_alive: bool,
    stop: Option<&AtomicBool>,
) -> Option<ReqInstance> {
    let (method, path, query, is_http11) = parse_request_line(reader, stop)?;
    let (headers, content_len) = read_headers(reader)?;
    let body_bytes = read_body_bytes(reader, &headers, content_len);
    let body = String::from_utf8_lossy(&body_bytes).into_owned();
    let keep_alive = allow_keep_alive && should_keep_alive(is_http11, &headers);
    let req_stream = stream.try_clone().ok()?;
    Some(ReqInstance {
        stream: req_stream, method, path, query, headers, body, body_bytes,
        resp_headers: Vec::new(), keep_alive, tls: None,
    })
}

pub fn parse_incoming_http(stream: TcpStream) -> Option<ReqInstance> {
    let cloned = stream.try_clone().ok()?;
    let mut reader = BufReader::new(cloned);
    parse_next_http(&mut reader, &stream, false, None)
}

pub fn write_req_response(req: &mut ReqInstance, status: u16, ctype: &str, body: &[u8]) {
    if let Some(ref ssl) = req.tls {
        let hdr = format_resp_header_with_extra(status, ctype, body.len(), req.keep_alive, &req.resp_headers);
        write_coalesced_bytes(hdr.as_bytes(), body, |chunk| { let _ = ssl.write_bytes(chunk); });
        return;
    }
    write_tcp_response(&mut req.stream, status, ctype, body, req.keep_alive, &req.resp_headers);
}

pub fn write_http_response(stream: &mut TcpStream, status: u16, ctype: &str, body: &[u8], keep_alive: bool) {
    write_tcp_response(stream, status, ctype, body, keep_alive, &[]);
}

pub fn parse_query_params(q: &str) -> HashMap<String, String> {
    let mut map = HashMap::new();
    for pair in q.split('&') {
        if pair.is_empty() {
            continue;
        }
        if let Some((k, v)) = pair.split_once('=') {
            map.insert(percent_decode(k), percent_decode(v));
        } else {
            map.insert(percent_decode(pair), String::new());
        }
    }
    map
}

pub fn percent_decode(s: &str) -> String {
    let bytes = s.as_bytes();
    let mut out = Vec::with_capacity(bytes.len());
    let mut i = 0;
    while i < bytes.len() {
        if bytes[i] == b'+' {
            out.push(b' ');
            i += 1;
        } else if bytes[i] == b'%' && i + 2 < bytes.len() {
            if let Ok(v) = u8::from_str_radix(&s[i + 1..i + 3], 16) {
                out.push(v);
                i += 3;
                continue;
            }
            out.push(bytes[i]);
            i += 1;
        } else {
            out.push(bytes[i]);
            i += 1;
        }
    }
    String::from_utf8_lossy(&out).into_owned()
}
