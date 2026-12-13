// SPDX-License-Identifier: Apache-2.0

use std::collections::{HashMap, VecDeque};
use std::io::{BufReader, ErrorKind};
use std::net::{TcpListener, TcpStream};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Condvar, Mutex, OnceLock};
use std::thread;
use std::time::Duration;

use crate::rt::ffi::{call_task_trampoline, read_arg, slice_to_str};
use super::parser::{parse_query_params, ReqInstance};
use super::server::{register_listener_slot, store_req_slot, take_req_slot};
#[cfg(unix)]
use super::tls_sys::accept_server_ssl;
use super::tls_sys::{create_server_ssl_ctx, SslHandle};

static TLS_CTXS: OnceLock<Mutex<HashMap<usize, u64>>> = OnceLock::new();

fn tls_ctxs() -> &'static Mutex<HashMap<usize, u64>> {
    TLS_CTXS.get_or_init(|| Mutex::new(HashMap::with_capacity(8)))
}

pub fn register_tls_server(sh: usize, cert_pem: &str, key_pem: &str) -> Result<(), String> {
    let ctx = create_server_ssl_ctx(cert_pem, key_pem)?;
    tls_ctxs().lock().unwrap_or_else(|e| e.into_inner()).insert(sh, ctx);
    Ok(())
}

pub fn server_ssl_ctx(sh: usize) -> Option<u64> {
    tls_ctxs().lock().unwrap_or_else(|e| e.into_inner()).get(&sh).copied()
}

pub fn drop_tls_server(sh: usize) {
    tls_ctxs().lock().unwrap_or_else(|e| e.into_inner()).remove(&sh);
}

pub fn dispatch_bind_tls(args_ptr: usize) -> u64 {
    let addr = slice_to_str(read_arg(args_ptr, 0), read_arg(args_ptr, 1));
    let cert = slice_to_str(read_arg(args_ptr, 2), read_arg(args_ptr, 3));
    let key = slice_to_str(read_arg(args_ptr, 4), read_arg(args_ptr, 5));
    let Ok(listener) = TcpListener::bind(addr) else { return 0; };
    let sh = register_listener_slot(listener);
    if register_tls_server(sh as usize, cert, key).is_err() {
        super::server::close_server_slot(sh as usize);
        return 0;
    }
    sh
}

#[cfg(unix)]
pub fn accept_tls_stream(ctx: u64, tcp: TcpStream) -> Option<(TcpStream, Arc<SslHandle>)> {
    use std::os::unix::io::AsRawFd;
    let fd = tcp.as_raw_fd();
    let ssl = accept_server_ssl(ctx, fd).ok()?;
    Some((tcp, Arc::new(ssl)))
}

#[cfg(not(unix))]
pub fn accept_tls_stream(_ctx: u64, _tcp: TcpStream) -> Option<(TcpStream, Arc<SslHandle>)> {
    None
}

fn parse_tls_req(tcp: &TcpStream, ssl: &Arc<SslHandle>) -> Option<ReqInstance> {
    let mut raw = Vec::with_capacity(2048);
    let mut chunk = [0u8; 2048];
    let hdr_end = loop {
        let n = ssl.read_bytes(&mut chunk).ok()?;
        if n == 0 { return None; }
        raw.extend_from_slice(&chunk[..n]);
        if let Some(pos) = raw.windows(4).position(|w| w == b"\r\n\r\n") { break pos; }
        if raw.len() > 65536 { return None; }
    };
    let hdr_str = String::from_utf8_lossy(&raw[..hdr_end]).into_owned();
    let mut lines = hdr_str.lines();
    let mut parts = lines.next()?.split_whitespace();
    let method = parts.next()?.to_string();
    let target = parts.next().unwrap_or("/");
    let (path, query) = target.split_once('?').map_or((target.to_string(), HashMap::new()), |(p, q)| (p.to_string(), parse_query_params(q)));
    let mut headers = HashMap::new();
    for l in lines {
        if let Some((k, v)) = l.split_once(':') { headers.insert(k.trim().to_ascii_lowercase(), v.trim().to_string()); }
    }
    let cl = headers.get("content-length").and_then(|v| v.parse::<usize>().ok()).unwrap_or(0).min(16 * 1024 * 1024);
    while raw.len() < hdr_end + 4 + cl {
        let Ok(n) = ssl.read_bytes(&mut chunk) else { break; };
        if n == 0 { break; }
        raw.extend_from_slice(&chunk[..n]);
    }
    let body_bytes = raw[hdr_end + 4..(hdr_end + 4 + cl).min(raw.len())].to_vec();
    let body = String::from_utf8_lossy(&body_bytes).into_owned();
    let ka = !headers.get("connection").is_some_and(|c| c.eq_ignore_ascii_case("close"));
    let st = tcp.try_clone().ok()?;
    let _ = BufReader::new(hdr_str.as_bytes());
    Some(ReqInstance {
        stream: st, method, path, query, headers, body, body_bytes,
        resp_headers: Vec::new(), keep_alive: ka, tls: Some(Arc::clone(ssl)),
    })
}

fn handle_tls_conn(ctx: u64, tcp: TcpStream, closed: &AtomicBool, tramp: usize, fn_addr: usize, env_ptr: u64) {
    let _ = tcp.set_read_timeout(Some(Duration::from_secs(5)));
    let Some((t, ssl)) = accept_tls_stream(ctx, tcp) else { return; };
    while !closed.load(Ordering::Acquire) {
        let Some(req) = parse_tls_req(&t, &ssl) else { break; };
        let ka = req.keep_alive;
        let req_id = store_req_slot(req);
        let (mut pair_out, mut ir_args) = ([0u64; 4], [0u64; 16]);
        ir_args[0] = env_ptr; ir_args[1] = req_id;
        let _ = call_task_trampoline(tramp, fn_addr, &ir_args, &mut pair_out);
        if take_req_slot(req_id as usize).is_some() || !ka { break; }
    }
}

pub fn run_tls_workers(
    ctx: u64, listener: &TcpListener, stop: &Arc<AtomicBool>, n_workers: usize, tramp: usize, fn_addr: usize, env_ptr: u64,
) -> u64 {
    let q = Arc::new((Mutex::new(VecDeque::<TcpStream>::new()), Condvar::new()));
    let closed = Arc::new(AtomicBool::new(false));
    let hs: Vec<_> = (0..n_workers).map(|_| {
        let (qc, cc) = (Arc::clone(&q), Arc::clone(&closed));
        thread::spawn(move || loop {
            let s = {
                let mut g = qc.0.lock().unwrap_or_else(|e| e.into_inner());
                while g.is_empty() && !cc.load(Ordering::Acquire) { g = qc.1.wait(g).unwrap_or_else(|e| e.into_inner()); }
                match g.pop_front() { Some(s) => s, None => break }
            };
            handle_tls_conn(ctx, s, &cc, tramp, fn_addr, env_ptr);
        })
    }).collect();
    let _ = listener.set_nonblocking(true);
    while !stop.load(Ordering::Acquire) {
        match listener.accept() {
            Ok((s, _)) => { let _ = s.set_nonblocking(false); q.0.lock().unwrap_or_else(|e| e.into_inner()).push_back(s); q.1.notify_one(); }
            Err(ref e) if e.kind() == ErrorKind::WouldBlock => thread::sleep(Duration::from_millis(2)),
            Err(_) => break,
        }
    }
    closed.store(true, Ordering::Release);
    q.1.notify_all();
    for h in hs { let _ = h.join(); }
    0
}
