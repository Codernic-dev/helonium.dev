// SPDX-License-Identifier: Apache-2.0

use std::collections::{HashMap, HashSet, VecDeque};
use std::io::{BufReader, ErrorKind};
use std::net::TcpStream;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Condvar, Mutex, OnceLock};
use std::thread;
use std::time::{Duration, Instant};

use crate::rt::containers::staging;
use crate::rt::ffi::{call_task_trampoline, read_arg, slice_to_str, write_ret};
use crate::rt::{alloc_rt_str, RtOp};

use super::parser::{parse_incoming_http, parse_next_http, write_req_response};
use super::reactor::{run_reactor_loop, IdleReactor};
use super::server::{close_server_slot, get_server_arc, read_req_peer_addr, store_req_slot, take_req_slot};

static CLOSED_IDS: OnceLock<Mutex<HashSet<usize>>> = OnceLock::new();
static STOP_FLAGS: OnceLock<Mutex<HashMap<usize, Vec<Arc<AtomicBool>>>>> = OnceLock::new();

struct WorkQueue {
    queue: Arc<(Mutex<VecDeque<TcpStream>>, Condvar)>,
    closed: Arc<AtomicBool>,
    reactor: Option<Arc<IdleReactor>>,
}

fn closed_ids() -> &'static Mutex<HashSet<usize>> {
    CLOSED_IDS.get_or_init(|| Mutex::new(HashSet::new()))
}

fn stop_flags() -> &'static Mutex<HashMap<usize, Vec<Arc<AtomicBool>>>> {
    STOP_FLAGS.get_or_init(|| Mutex::new(HashMap::new()))
}

fn register_stop_flag(sh: usize) -> Arc<AtomicBool> {
    let flag = Arc::new(AtomicBool::new(is_server_closed(sh)));
    stop_flags().lock().unwrap_or_else(|e| e.into_inner()).entry(sh).or_default().push(Arc::clone(&flag));
    flag
}

pub(super) fn dispatch_server_close(sh: usize) -> u64 {
    close_server_slot(sh);
    closed_ids().lock().unwrap_or_else(|e| e.into_inner()).insert(sh);
    if let Some(flags) = stop_flags().lock().unwrap_or_else(|e| e.into_inner()).remove(&sh) {
        for f in flags { f.store(true, Ordering::Release); }
    }
    0
}

fn is_server_closed(sh: usize) -> bool {
    get_server_arc(sh).is_none() || closed_ids().lock().unwrap_or_else(|e| e.into_inner()).contains(&sh)
}

fn handle_pooled_conn(mut stream: TcpStream, q: &WorkQueue, tramp: usize, fn_addr: usize, env_ptr: u64) {
    let _ = stream.set_read_timeout(Some(Duration::from_millis(200)));
    let Ok(cloned) = stream.try_clone() else { return; };
    let mut reader = BufReader::new(cloned);
    while !q.closed.load(Ordering::Acquire) {
        let Some(req) = parse_next_http(&mut reader, &stream, true, Some(&q.closed)) else { break; };
        let ka = req.keep_alive;
        let req_id = store_req_slot(req);
        let (mut pair_out, mut ir_args) = ([0u64; 4], [0u64; 16]);
        ir_args[0] = env_ptr; ir_args[1] = req_id;
        let _ = call_task_trampoline(tramp, fn_addr, &ir_args, &mut pair_out);
        if take_req_slot(req_id as usize).is_some() || !ka { break; }
        if reader.buffer().is_empty() {
            if let Some(rx) = &q.reactor {
                match rx.park(stream) {
                    Ok(()) => return,
                    Err(s) => stream = s,
                }
            }
        }
    }
}

fn worker_loop(q: &WorkQueue, tramp: usize, fn_addr: usize, env_ptr: u64) {
    loop {
        let stream = {
            let mut g = q.queue.0.lock().unwrap_or_else(|e| e.into_inner());
            while g.is_empty() && !q.closed.load(Ordering::Acquire) {
                g = q.queue.1.wait(g).unwrap_or_else(|e| e.into_inner());
            }
            match g.pop_front() {
                Some(s) => s,
                None if q.closed.load(Ordering::Acquire) => break,
                None => continue,
            }
        };
        handle_pooled_conn(stream, q, tramp, fn_addr, env_ptr);
    }
}

fn dispatch_serve_workers(args_ptr: usize) -> u64 {
    let (sh, req_workers) = (read_arg(args_ptr, 0) as usize, read_arg(args_ptr, 1) as i64);
    let (tramp, fn_addr, env_ptr) = (read_arg(args_ptr, 2) as usize, read_arg(args_ptr, 3) as usize, read_arg(args_ptr, 4));
    let Some(listener) = get_server_arc(sh) else { return 0; };
    let stop = register_stop_flag(sh);
    let n_workers = if req_workers <= 0 { crate::sys_limits::SystemBudget::for_host().max_worker_threads } else { (req_workers as usize).min(256) }.max(1);
    if let Some(ctx) = super::tls_server::server_ssl_ctx(sh) {
        return super::tls_server::run_tls_workers(ctx, &listener, &stop, n_workers, tramp, fn_addr, env_ptr);
    }
    let rx = IdleReactor::new().map(Arc::new);
    let q = Arc::new(WorkQueue {
        queue: Arc::new((Mutex::new(VecDeque::with_capacity(n_workers * 4)), Condvar::new())),
        closed: Arc::new(AtomicBool::new(false)),
        reactor: rx.clone(),
    });
    let r_th = rx.map(|r| { let (c, qc) = (Arc::clone(&q.closed), Arc::clone(&q.queue)); thread::spawn(move || run_reactor_loop(r, c, qc)) });
    let handles: Vec<_> = (0..n_workers).map(|_| { let qc = Arc::clone(&q); thread::spawn(move || worker_loop(&qc, tramp, fn_addr, env_ptr)) }).collect();
    run_accept_loop(&listener, &stop, &q);
    q.closed.store(true, Ordering::Release);
    q.queue.1.notify_all();
    for h in handles { let _ = h.join(); }
    if let Some(rh) = r_th { let _ = rh.join(); }
    0
}

fn run_accept_loop(listener: &std::net::TcpListener, stop: &AtomicBool, q: &WorkQueue) {
    let _ = listener.set_nonblocking(true);
    while !stop.load(Ordering::Acquire) {
        match listener.accept() {
            Ok((stream, _)) => {
                let _ = stream.set_nodelay(true);
                let _ = stream.set_nonblocking(false);
                q.queue.0.lock().unwrap_or_else(|e| e.into_inner()).push_back(stream);
                q.queue.1.notify_one();
            }
            Err(ref e) if e.kind() == ErrorKind::WouldBlock => thread::sleep(Duration::from_millis(2)),
            Err(_) => break,
        }
    }
    let _ = listener.set_nonblocking(false);
}

fn accept_with_timeout(sh: usize, timeout_ms: i64) -> Option<u64> {
    if is_server_closed(sh) { return None; }
    let listener = get_server_arc(sh)?;
    let _ = listener.set_nonblocking(true);
    let deadline = if timeout_ms <= 0 { None } else { Some(Instant::now() + Duration::from_millis(timeout_ms as u64)) };
    let res = loop {
        match listener.accept() {
            Ok((stream, _)) => {
                let _ = stream.set_nodelay(true);
                let _ = stream.set_nonblocking(false);
                break parse_incoming_http(stream).map(store_req_slot);
            }
            Err(ref e) if e.kind() == ErrorKind::WouldBlock => {
                let Some(dl) = deadline else { break None; };
                let now = Instant::now();
                if now >= dl { break None; }
                thread::sleep((dl - now).min(Duration::from_millis(5)));
            }
            Err(_) => break None,
        }
    };
    let _ = listener.set_nonblocking(false);
    res
}

fn dispatch_respond_bytes(args_ptr: usize) -> u64 {
    let rh = read_arg(args_ptr, 0) as usize;
    let status = read_arg(args_ptr, 1) as u16;
    let ctype = slice_to_str(read_arg(args_ptr, 2), read_arg(args_ptr, 3)).to_owned();
    let bytes = crate::rt::bytes_store::read_bytes_buf(read_arg(args_ptr, 4));
    if let Some(mut req) = take_req_slot(rh) {
        write_req_response(&mut req, status, &ctype, &bytes);
    }
    0
}

fn opt_req_ret(opt: Option<u64>) -> u64 {
    if let Some(id) = opt { staging::stage_set(&[id]); 1 } else { staging::stage_clear(); 0 }
}

pub(super) fn dispatch_http_ext(op: u64, args_ptr: usize, rets_ptr: usize) -> Option<u64> {
    let a = |i: usize| read_arg(args_ptr, i);
    match op {
        x if x == RtOp::HttpServerServeWorkers as u64 => Some(dispatch_serve_workers(args_ptr)),
        x if x == RtOp::HttpServerTryAccept as u64 => Some(opt_req_ret(accept_with_timeout(a(0) as usize, 0))),
        x if x == RtOp::HttpServerAcceptTimeout as u64 => Some(opt_req_ret(accept_with_timeout(a(0) as usize, a(1) as i64))),
        x if x == RtOp::HttpServerLocalAddr as u64 => {
            let s = get_server_arc(a(0) as usize).and_then(|l| l.local_addr().ok()).map(|ad| ad.to_string()).unwrap_or_default();
            let (p, l) = alloc_rt_str(s);
            write_ret(rets_ptr, 0, p); write_ret(rets_ptr, 1, l); Some(0)
        }
        x if x == RtOp::HttpServerIsClosed as u64 => Some(u64::from(is_server_closed(a(0) as usize))),
        x if x == RtOp::HttpServerShutdown as u64 => Some(dispatch_server_close(a(0) as usize)),
        x if x == RtOp::HttpServerClone as u64 => Some(a(0)),
        x if x == RtOp::HttpReqRemoteAddr as u64 => {
            let (p, l) = alloc_rt_str(read_req_peer_addr(a(0) as usize));
            write_ret(rets_ptr, 0, p); write_ret(rets_ptr, 1, l); Some(0)
        }
        x if x == RtOp::HttpReqRespondBytes as u64 => Some(dispatch_respond_bytes(args_ptr)),
        _ => None,
    }
}
