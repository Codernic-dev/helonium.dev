// SPDX-License-Identifier: Apache-2.0

use std::collections::{HashMap, VecDeque};
use std::sync::{Mutex, OnceLock};
use std::time::Duration;

use super::client_pool::pooled_roundtrip_bytes;
use super::resp_fmt::sanitize_hdr;
use super::tls::parse_http_url;
use crate::rt::alloc_rt_str;
use crate::rt::ffi::{read_arg, slice_to_str, write_ret};
use crate::rt::json::{parse_json_str, JsonVal};

struct RespMeta {
    bytes: Vec<u8>,
    headers: HashMap<String, String>,
}

type RespMetaStore = (HashMap<u64, RespMeta>, VecDeque<u64>);

static RESP_META: OnceLock<Mutex<RespMetaStore>> = OnceLock::new();

fn resp_meta() -> &'static Mutex<RespMetaStore> {
    RESP_META.get_or_init(|| Mutex::new((HashMap::with_capacity(64), VecDeque::with_capacity(64))))
}

pub fn record_resp_meta(body_ptr: u64, bytes: Vec<u8>, headers: HashMap<String, String>) {
    let mut g = resp_meta().lock().unwrap_or_else(|e| e.into_inner());
    if g.0.len() >= 1024 {
        if let Some(old) = g.1.pop_front() { g.0.remove(&old); }
    }
    g.1.push_back(body_ptr);
    g.0.insert(body_ptr, RespMeta { bytes, headers });
}

pub fn get_resp_header(body_ptr: u64, name: &str) -> Option<String> {
    let g = resp_meta().lock().unwrap_or_else(|e| e.into_inner());
    g.0.get(&body_ptr).and_then(|m| m.headers.get(&name.to_ascii_lowercase()).cloned())
}

pub fn get_resp_headers_all(body_ptr: u64) -> HashMap<String, String> {
    let g = resp_meta().lock().unwrap_or_else(|e| e.into_inner());
    g.0.get(&body_ptr).map(|m| m.headers.clone()).unwrap_or_default()
}

pub fn get_resp_body_bytes(body_ptr: u64) -> Option<Vec<u8>> {
    let g = resp_meta().lock().unwrap_or_else(|e| e.into_inner());
    g.0.get(&body_ptr).map(|m| m.bytes.clone())
}

pub(super) fn build_headers_from_json(method: &str, req: &mut String, headers_json: &str, body: &str) {
    let (mut has_ct, mut has_cl) = (false, false);
    if let Some(JsonVal::Object(pairs)) = parse_json_str(headers_json) {
        for (k, v) in pairs {
            if k.eq_ignore_ascii_case("content-type") { has_ct = true; }
            if k.eq_ignore_ascii_case("content-length") { has_cl = true; }
            let s = match v {
                JsonVal::Str(s) => s, JsonVal::Int(n) => n.to_string(),
                JsonVal::Float(f) => f.to_string(), JsonVal::Bool(b) => b.to_string(),
                _ => String::new(),
            };
            req.push_str(&format!("{}: {}\r\n", sanitize_hdr(&k), sanitize_hdr(&s)));
        }
    }
    if !has_ct && !body.is_empty() { req.push_str("Content-Type: application/json\r\n"); }
    let needs_cl = !body.is_empty() || matches!(method.to_ascii_uppercase().as_str(), "POST" | "PUT" | "PATCH");
    if !has_cl && needs_cl { req.push_str(&format!("Content-Length: {}\r\n", body.len())); }
}

pub fn execute_http_request_bytes(
    method: &str, url: &str, headers_json: &str, body: &str, timeout_ms: i64,
) -> (i64, Vec<u8>, HashMap<String, String>) {
    let (use_tls, addr, host_only, path) = parse_http_url(url);
    let timeout = if timeout_ms > 0 { Duration::from_millis(timeout_ms as u64) } else { Duration::from_secs(10) };
    let mut hdrs = String::new();
    build_headers_from_json(method, &mut hdrs, headers_json, body);
    pooled_roundtrip_bytes(method, &addr, &host_only, &path, use_tls, &hdrs, body, timeout)
}

pub fn execute_http_request(
    method: &str, url: &str, headers_json: &str, body: &str, timeout_ms: i64,
) -> (i64, String, HashMap<String, String>) {
    let (st, bytes, hdrs) = execute_http_request_bytes(method, url, headers_json, body, timeout_ms);
    (st, String::from_utf8_lossy(&bytes).into_owned(), hdrs)
}

pub fn dispatch_http_request_full(args_ptr: usize, rets_ptr: usize) -> u64 {
    let method = slice_to_str(read_arg(args_ptr, 0), read_arg(args_ptr, 1));
    let url = slice_to_str(read_arg(args_ptr, 2), read_arg(args_ptr, 3));
    let headers_json = slice_to_str(read_arg(args_ptr, 4), read_arg(args_ptr, 5));
    let body = slice_to_str(read_arg(args_ptr, 6), read_arg(args_ptr, 7));
    let timeout_ms = read_arg(args_ptr, 8) as i64;

    let (status, raw_bytes, headers) = execute_http_request_bytes(method, url, headers_json, body, timeout_ms);
    let resp_str = String::from_utf8_lossy(&raw_bytes).into_owned();
    let (p, l) = alloc_rt_str(resp_str);
    record_resp_meta(p, raw_bytes, headers);
    write_ret(rets_ptr, 0, status as u64);
    write_ret(rets_ptr, 1, p);
    write_ret(rets_ptr, 2, l);
    0
}
