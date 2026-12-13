// SPDX-License-Identifier: Apache-2.0

pub mod client;
pub mod client_pool;
pub mod parser;
pub mod pool;
pub mod reactor;
pub mod req_ext;
pub mod request_full;
pub mod resp_fmt;
pub mod router;
pub mod server;
pub mod sse;
pub mod sse_proxy;
pub mod tls;
pub mod tls_server;
pub mod tls_sys;
pub mod ws_codec;
pub mod ws_session;
pub mod ws_upgrade;

pub use client::send_http_request;
pub use parser::{parse_incoming_http, parse_query_params, percent_decode, ReqInstance};
pub use server::dispatch;

pub fn dispatch_http(op: u64, args_ptr: usize, rets_ptr: usize) -> u64 {
    if op == crate::rt::RtOp::HttpRequestFull as u64 {
        return request_full::dispatch_http_request_full(args_ptr, rets_ptr);
    }
    if op == crate::rt::RtOp::RouterNew as u64 {
        return router::dispatch_router_new();
    }
    if op == crate::rt::RtOp::RouterAdd as u64 {
        return router::dispatch_router_add(args_ptr);
    }
    if op == crate::rt::RtOp::RouterMatch as u64 {
        return router::dispatch_router_match(args_ptr);
    }
    if op == crate::rt::RtOp::RouterParam as u64 {
        return router::dispatch_router_param(args_ptr, rets_ptr);
    }
    if let Some(rc) = sse::dispatch_sse(op, args_ptr, rets_ptr) {
        return rc;
    }
    if op == crate::rt::RtOp::HttpReqUpgradeWs as u64 {
        return ws_upgrade::upgrade_ws_req(crate::rt::ffi::read_arg(args_ptr, 0) as usize);
    }
    if op == crate::rt::RtOp::HttpServerBindTls as u64 {
        return tls_server::dispatch_bind_tls(args_ptr);
    }
    if op == crate::rt::RtOp::HttpClientPoolStats as u64 {
        return client_pool::pool_count() as u64;
    }
    if let Some(rc) = ws_session::dispatch_ws(op, args_ptr, rets_ptr) {
        return rc;
    }
    if let Some(rc) = pool::dispatch_http_ext(op, args_ptr, rets_ptr) {
        return rc;
    }
    if let Some(rc) = req_ext::dispatch_req_ext(op, args_ptr, rets_ptr) {
        return rc;
    }
    if let Some(rc) = req_ext::dispatch_resp_ext(op, args_ptr, rets_ptr) {
        return rc;
    }
    server::dispatch(op, args_ptr, rets_ptr)
}
