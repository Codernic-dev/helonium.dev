// SPDX-License-Identifier: Apache-2.0

use std::collections::HashMap;
use std::io::{ErrorKind, Read, Write};
use std::sync::{Mutex, OnceLock};
use std::time::{Duration, Instant};

use super::tls::{decode_chunked_body, split_and_decode_http_bytes, TransportStream};

struct PooledStream {
    stream: TransportStream,
    parked_at: Instant,
}

static CLIENT_POOL: OnceLock<Mutex<HashMap<String, Vec<PooledStream>>>> = OnceLock::new();

fn pool() -> &'static Mutex<HashMap<String, Vec<PooledStream>>> {
    CLIENT_POOL.get_or_init(|| Mutex::new(HashMap::with_capacity(16)))
}

pub fn pool_count() -> i64 {
    pool().lock().unwrap_or_else(|e| e.into_inner()).values().map(Vec::len).sum::<usize>() as i64
}

pub fn acquire_stream(key: &str, addr: &str, host: &str, use_tls: bool, timeout: Duration) -> Option<(TransportStream, bool)> {
    let now = Instant::now();
    let cached = {
        let mut g = pool().lock().unwrap_or_else(|e| e.into_inner());
        let list = g.entry(key.to_string()).or_default();
        list.retain(|e| now.duration_since(e.parked_at) < Duration::from_secs(30));
        list.pop().map(|e| e.stream)
    };
    if let Some(s) = cached {
        s.set_timeouts(Some(timeout), Some(timeout));
        return Some((s, true));
    }
    TransportStream::connect(addr, host, use_tls, timeout).ok().map(|s| (s, false))
}

pub fn release_stream(key: &str, stream: TransportStream) {
    let mut g = pool().lock().unwrap_or_else(|e| e.into_inner());
    let total: usize = g.values().map(Vec::len).sum();
    if total >= 32 { return; }
    let list = g.entry(key.to_string()).or_default();
    if list.len() < 4 {
        list.push(PooledStream { stream, parked_at: Instant::now() });
    }
}

fn parse_hdr_meta(hdr: &str) -> (usize, bool, bool) {
    let mut cl = None;
    let mut chunked = false;
    let mut close = false;
    for line in hdr.lines().skip(1) {
        if let Some((k, v)) = line.split_once(':') {
            let lk = k.trim().to_ascii_lowercase();
            let lv = v.trim().to_ascii_lowercase();
            if lk == "content-length" { cl = lv.parse::<usize>().ok(); }
            else if lk == "transfer-encoding" && lv.contains("chunked") { chunked = true; }
            else if lk == "connection" && lv.contains("close") { close = true; }
        }
    }
    (cl.unwrap_or(0), chunked, close)
}

fn read_until_chunk_end(stream: &mut TransportStream, raw: &mut Vec<u8>, hdr_end: usize) {
    let mut buf = [0u8; 2048];
    while !raw[hdr_end + 4..].windows(5).any(|w| w == b"0\r\n\r\n") && raw.len() < 16 * 1024 * 1024 {
        match stream.read(&mut buf) {
            Ok(0) | Err(_) => break,
            Ok(n) => raw.extend_from_slice(&buf[..n]),
        }
    }
}

pub fn read_keepalive_response_for(method: &str, stream: &mut TransportStream) -> Option<(Vec<u8>, bool)> {
    let mut raw = Vec::with_capacity(1024);
    let mut buf = [0u8; 2048];
    let hdr_end = loop {
        match stream.read(&mut buf) {
            Ok(0) => return None,
            Ok(n) => raw.extend_from_slice(&buf[..n]),
            Err(ref e) if matches!(e.kind(), ErrorKind::WouldBlock | ErrorKind::TimedOut) => return None,
            Err(_) => return None,
        }
        if let Some(pos) = raw.windows(4).position(|w| w == b"\r\n\r\n") { break pos; }
        if raw.len() > 65536 { return None; }
    };
    let hdr_str = String::from_utf8_lossy(&raw[..hdr_end]).into_owned();
    let status = hdr_str.lines().next().and_then(|l| l.split_whitespace().nth(1)).and_then(|c| c.parse::<u16>().ok()).unwrap_or(200);
    let (cl, chunked, conn_close) = parse_hdr_meta(&hdr_str);
    if method.eq_ignore_ascii_case("HEAD") || status == 204 || status == 304 || (100..200).contains(&status) {
        return Some((raw, !conn_close));
    }
    if chunked {
        read_until_chunk_end(stream, &mut raw, hdr_end);
        let _ = decode_chunked_body(&raw[hdr_end + 4..]);
        return Some((raw, !conn_close));
    }
    while raw.len() < hdr_end + 4 + cl {
        match stream.read(&mut buf) {
            Ok(0) | Err(_) => return Some((raw, false)),
            Ok(n) => raw.extend_from_slice(&buf[..n]),
        }
    }
    Some((raw, !conn_close))
}

pub fn read_keepalive_response(stream: &mut TransportStream) -> Option<(Vec<u8>, bool)> {
    read_keepalive_response_for("GET", stream)
}

pub fn pooled_roundtrip_bytes(
    method: &str, addr: &str, host: &str, path: &str, use_tls: bool, hdrs: &str, body: &str, timeout: Duration,
) -> (i64, Vec<u8>, HashMap<String, String>) {
    let key = format!("{use_tls}:{addr}:{host}");
    let req = format!("{method} {path} HTTP/1.1\r\nHost: {host}\r\n{hdrs}Connection: keep-alive\r\n\r\n{body}");
    for attempt in 0..2 {
        let Some((mut stream, from_pool)) = acquire_stream(&key, addr, host, use_tls, timeout) else {
            return (0, Vec::new(), HashMap::new());
        };
        if stream.write_all(req.as_bytes()).is_err() || stream.flush().is_err() {
            if from_pool && attempt == 0 { continue; }
            return (0, Vec::new(), HashMap::new());
        }
        if let Some((raw, reusable)) = read_keepalive_response_for(method, &mut stream) {
            if reusable { release_stream(&key, stream); }
            return split_and_decode_http_bytes(&raw);
        }
        if !from_pool || attempt == 1 { break; }
    }
    (0, Vec::new(), HashMap::new())
}

pub fn pooled_roundtrip(
    method: &str, addr: &str, host: &str, path: &str, use_tls: bool, hdrs: &str, body: &str, timeout: Duration,
) -> (i64, String, HashMap<String, String>) {
    let (st, bytes, hdrs) = pooled_roundtrip_bytes(method, addr, host, path, use_tls, hdrs, body, timeout);
    (st, String::from_utf8_lossy(&bytes).into_owned(), hdrs)
}
