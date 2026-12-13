// SPDX-License-Identifier: Apache-2.0

use std::io::{BufRead, BufReader, Read, Write};
use std::net::TcpStream;

use crate::rt::json::{parse_json_str, JsonVal};

pub fn http_status_reason(status: u16) -> &'static str {
    match status {
        200 => "OK", 201 => "Created", 202 => "Accepted", 204 => "No Content",
        301 => "Moved Permanently", 302 => "Found", 304 => "Not Modified",
        307 => "Temporary Redirect", 308 => "Permanent Redirect",
        400 => "Bad Request", 401 => "Unauthorized", 403 => "Forbidden", 404 => "Not Found",
        405 => "Method Not Allowed", 409 => "Conflict", 413 => "Payload Too Large",
        415 => "Unsupported Media Type", 422 => "Unprocessable Entity", 429 => "Too Many Requests",
        500 => "Internal Server Error", 502 => "Bad Gateway", 503 => "Service Unavailable",
        504 => "Gateway Timeout", _ => "OK",
    }
}

pub fn sanitize_hdr(v: &str) -> String {
    v.chars().filter(|&c| c != '\r' && c != '\n').collect()
}

pub fn parse_headers_json(headers_json: &str) -> Vec<(String, String)> {
    let mut out = Vec::new();
    let trimmed = headers_json.trim();
    if let Some(JsonVal::Object(pairs)) = parse_json_str(trimmed) {
        for (k, v) in pairs {
            let val = match v {
                JsonVal::Str(s) => s,
                JsonVal::Int(n) => n.to_string(),
                JsonVal::Float(f) => f.to_string(),
                JsonVal::Bool(b) => b.to_string(),
                _ => continue,
            };
            out.push((sanitize_hdr(&k), sanitize_hdr(&val)));
        }
        return out;
    }
    for line in trimmed.split('\n') {
        if let Some((k, v)) = line.split_once(':') {
            let key = sanitize_hdr(k.trim());
            if !key.is_empty() {
                out.push((key, sanitize_hdr(v.trim())));
            }
        }
    }
    out
}

pub fn format_resp_header_with_extra(
    status: u16, ctype: &str, len: usize, keep_alive: bool, extra: &[(String, String)],
) -> String {
    let reason = http_status_reason(status);
    let conn = if keep_alive { "keep-alive" } else { "close" };
    let mut hdr = format!(
        "HTTP/1.1 {status} {reason}\r\nContent-Type: {}\r\nContent-Length: {len}\r\nConnection: {conn}\r\n",
        sanitize_hdr(ctype)
    );
    for (k, v) in extra {
        if k.eq_ignore_ascii_case("content-type") || k.eq_ignore_ascii_case("content-length") || k.eq_ignore_ascii_case("connection") {
            continue;
        }
        hdr.push_str(&format!("{}: {}\r\n", sanitize_hdr(k), sanitize_hdr(v)));
    }
    hdr.push_str("\r\n");
    hdr
}

pub fn write_coalesced_bytes<F: FnMut(&[u8])>(hdr: &[u8], body: &[u8], mut send: F) {
    if body.len() <= 1_048_576 {
        let mut pkt = Vec::with_capacity(hdr.len() + body.len());
        pkt.extend_from_slice(hdr);
        pkt.extend_from_slice(body);
        send(&pkt);
    } else {
        send(hdr);
        send(body);
    }
}

pub fn write_tcp_response(
    stream: &mut TcpStream, status: u16, ctype: &str, body: &[u8], keep_alive: bool, extra: &[(String, String)],
) {
    let hdr = format_resp_header_with_extra(status, ctype, body.len(), keep_alive, extra);
    write_coalesced_bytes(hdr.as_bytes(), body, |c| { let _ = stream.write_all(c); });
    let _ = stream.flush();
}

pub fn read_chunked_req_body(reader: &mut BufReader<TcpStream>) -> Vec<u8> {
    let mut out = Vec::new();
    let mut line = String::new();
    while out.len() < 16 * 1024 * 1024 {
        line.clear();
        if reader.read_line(&mut line).unwrap_or(0) == 0 { break; }
        let hex = line.trim().split(';').next().unwrap_or("");
        let Ok(sz) = usize::from_str_radix(hex, 16) else { break; };
        if sz == 0 {
            let mut crlf = String::new();
            let _ = reader.read_line(&mut crlf);
            break;
        }
        if out.len() + sz > 16 * 1024 * 1024 { break; }
        let mut chunk = vec![0u8; sz];
        if reader.read_exact(&mut chunk).is_err() { break; }
        out.extend_from_slice(&chunk);
        let mut crlf = [0u8; 2];
        let _ = reader.read_exact(&mut crlf);
    }
    out
}
