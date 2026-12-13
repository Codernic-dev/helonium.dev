// SPDX-License-Identifier: Apache-2.0

use std::net::TcpListener;
use std::sync::{Arc, Mutex, OnceLock};
use std::time::Duration;

use crate::rt::ffi::{read_arg, slice_to_str, write_ret};
use crate::rt::http::client::send_http_request_bytes;
use crate::rt::http::parser::{parse_incoming_http, write_req_response, ReqInstance};
use crate::rt::http::request_full::record_resp_meta;
use crate::rt::{alloc_rt_str, RtOp};

static SERVERS: OnceLock<Mutex<Vec<Option<Arc<TcpListener>>>>> = OnceLock::new();
static REQUESTS: OnceLock<Mutex<Vec<Option<ReqInstance>>>> = OnceLock::new();

fn servers() -> &'static Mutex<Vec<Option<Arc<TcpListener>>>> {
    SERVERS.get_or_init(|| {
        let mut v = Vec::with_capacity(16);
        v.push(None);
        Mutex::new(v)
    })
}

fn requests() -> &'static Mutex<Vec<Option<ReqInstance>>> {
    REQUESTS.get_or_init(|| {
        let mut v = Vec::with_capacity(64);
        v.push(None);
        Mutex::new(v)
    })
}

fn dispatch_client(op: u64, args_ptr: usize, rets_ptr: usize) -> Option<u64> {
    if op == RtOp::HttpGet as u64 {
        let url = slice_to_str(read_arg(args_ptr, 0), read_arg(args_ptr, 1));
        let (status, raw_bytes, hdrs) = send_http_request_bytes("GET", url, None);
        let (p, l) = alloc_rt_str(String::from_utf8_lossy(&raw_bytes).into_owned());
        record_resp_meta(p, raw_bytes, hdrs);
        write_ret(rets_ptr, 0, status as u64);
        write_ret(rets_ptr, 1, p);
        write_ret(rets_ptr, 2, l);
        return Some(0);
    }
    if op == RtOp::HttpPostJson as u64 {
        let url = slice_to_str(read_arg(args_ptr, 0), read_arg(args_ptr, 1));
        let req_body = slice_to_str(read_arg(args_ptr, 2), read_arg(args_ptr, 3));
        let (status, raw_bytes, hdrs) = send_http_request_bytes("POST", url, Some(req_body));
        let (p, l) = alloc_rt_str(String::from_utf8_lossy(&raw_bytes).into_owned());
        record_resp_meta(p, raw_bytes, hdrs);
        write_ret(rets_ptr, 0, status as u64);
        write_ret(rets_ptr, 1, p);
        write_ret(rets_ptr, 2, l);
        return Some(0);
    }
    None
}

pub(super) fn register_listener_slot(listener: TcpListener) -> u64 {
    let mut g = servers().lock().unwrap_or_else(|e| e.into_inner());
    let id = g.len() as u64;
    g.push(Some(Arc::new(listener)));
    id
}

fn dispatch_server_bind(args_ptr: usize) -> u64 {
    let addr = slice_to_str(read_arg(args_ptr, 0), read_arg(args_ptr, 1));
    match TcpListener::bind(addr) {
        Ok(listener) => register_listener_slot(listener),
        Err(_) => 0,
    }
}

fn dispatch_server_accept(args_ptr: usize) -> u64 {
    let sh = read_arg(args_ptr, 0) as usize;
    let listener = {
        let g = servers().lock().unwrap_or_else(|e| e.into_inner());
        g.get(sh).and_then(|o| o.clone())
    };
    let Some(listener) = listener else { return 0 };
    let Ok((stream, _)) = listener.accept() else { return 0 };
    let _ = stream.set_nodelay(true);
    let _ = stream.set_read_timeout(Some(Duration::from_secs(10)));
    let Some(req) = parse_incoming_http(stream) else { return 0 };
    let mut rg = requests().lock().unwrap_or_else(|e| e.into_inner());
    let id = rg.len() as u64;
    rg.push(Some(req));
    id
}

fn dispatch_server(op: u64, args_ptr: usize) -> Option<u64> {
    if op == RtOp::HttpServerBind as u64 {
        return Some(dispatch_server_bind(args_ptr));
    }
    if op == RtOp::HttpServerAccept as u64 {
        return Some(dispatch_server_accept(args_ptr));
    }
    if op == RtOp::HttpServerClose as u64 {
        return Some(super::pool::dispatch_server_close(read_arg(args_ptr, 0) as usize));
    }
    None
}

fn dispatch_req_info(op: u64, args_ptr: usize, rets_ptr: usize) -> Option<u64> {
    let rh = read_arg(args_ptr, 0) as usize;
    let s = {
        let rg = requests().lock().unwrap_or_else(|e| e.into_inner());
        let item = rg.get(rh).and_then(|o| o.as_ref());
        match op {
            x if x == RtOp::HttpReqMethod as u64 => item.map(|r| r.method.clone()),
            x if x == RtOp::HttpReqPath as u64 => item.map(|r| r.path.clone()),
            x if x == RtOp::HttpReqBody as u64 => item.map(|r| r.body.clone()),
            x if x == RtOp::HttpReqQuery as u64 => {
                let k = slice_to_str(read_arg(args_ptr, 1), read_arg(args_ptr, 2));
                item.and_then(|r| r.query.get(k).cloned())
            }
            x if x == RtOp::HttpReqHeader as u64 => {
                let k = slice_to_str(read_arg(args_ptr, 1), read_arg(args_ptr, 2)).to_ascii_lowercase();
                item.and_then(|r| r.headers.get(&k).cloned())
            }
            _ => return None,
        }.unwrap_or_default()
    };
    let (p, l) = alloc_rt_str(s);
    write_ret(rets_ptr, 0, p);
    write_ret(rets_ptr, 1, l);
    Some(0)
}

fn dispatch_respond(args_ptr: usize) -> u64 {
    let rh = read_arg(args_ptr, 0) as usize;
    let status = read_arg(args_ptr, 1) as u16;
    let ctype = slice_to_str(read_arg(args_ptr, 2), read_arg(args_ptr, 3));
    let body = slice_to_str(read_arg(args_ptr, 4), read_arg(args_ptr, 5));
    if let Some(mut r) = take_req_slot(rh) {
        write_req_response(&mut r, status, ctype, body.as_bytes());
    }
    0
}

pub(super) fn get_server_arc(sh: usize) -> Option<Arc<TcpListener>> {
    servers().lock().unwrap_or_else(|e| e.into_inner()).get(sh).and_then(|s| s.clone())
}

pub(super) fn close_server_slot(sh: usize) {
    if let Some(slot) = servers().lock().unwrap_or_else(|e| e.into_inner()).get_mut(sh) {
        *slot = None;
    }
}

pub(super) fn store_req_slot(req: ReqInstance) -> u64 {
    let mut r = requests().lock().unwrap_or_else(|e| e.into_inner());
    let id = r.len() as u64;
    r.push(Some(req));
    id
}

pub(super) fn take_req_slot(rh: usize) -> Option<ReqInstance> {
    requests().lock().unwrap_or_else(|e| e.into_inner()).get_mut(rh).and_then(Option::take)
}

pub(super) fn read_req_slot<R>(rh: usize, f: impl FnOnce(&ReqInstance) -> R) -> Option<R> {
    let g = requests().lock().unwrap_or_else(|e| e.into_inner());
    g.get(rh).and_then(|o| o.as_ref()).map(f)
}

pub(super) fn mutate_req_slot(rh: usize, f: impl FnOnce(&mut ReqInstance)) {
    let mut g = requests().lock().unwrap_or_else(|e| e.into_inner());
    if let Some(Some(r)) = g.get_mut(rh) {
        f(r);
    }
}

pub(super) fn read_req_peer_addr(rh: usize) -> String {
    let g = requests().lock().unwrap_or_else(|e| e.into_inner());
    g.get(rh).and_then(|o| o.as_ref()).and_then(|r| r.stream.peer_addr().ok()).map(|a| a.to_string()).unwrap_or_default()
}

pub fn dispatch(op: u64, args_ptr: usize, rets_ptr: usize) -> u64 {
    if let Some(rc) = dispatch_client(op, args_ptr, rets_ptr) {
        return rc;
    }
    if let Some(rc) = dispatch_server(op, args_ptr) {
        return rc;
    }
    if let Some(rc) = dispatch_req_info(op, args_ptr, rets_ptr) {
        return rc;
    }
    if op == RtOp::HttpReqRespond as u64 {
        return dispatch_respond(args_ptr);
    }
    0
}
