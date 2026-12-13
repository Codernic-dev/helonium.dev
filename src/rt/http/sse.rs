// SPDX-License-Identifier: Apache-2.0

use std::io::Write;
use std::net::TcpStream;
use std::sync::{Mutex, OnceLock};
use std::time::Duration;

use crate::rt::alloc_rt_str;
use crate::rt::ffi::{read_arg, slice_to_str, write_ret};
use crate::rt::http::server::take_req_slot;
use crate::rt::RtOp;

struct SseConn {
    stream: TcpStream,
    open: bool,
}

static SSE_CONNS: OnceLock<Mutex<Vec<Option<SseConn>>>> = OnceLock::new();

fn sse_conns() -> &'static Mutex<Vec<Option<SseConn>>> {
    SSE_CONNS.get_or_init(|| Mutex::new(vec![None]))
}

pub fn start_sse(rh: usize) -> u64 {
    let Some(mut req) = take_req_slot(rh) else { return 0; };
    let _ = req.stream.set_write_timeout(Some(Duration::from_secs(10)));
    let hdr = concat!(
        "HTTP/1.1 200 OK\r\n",
        "Content-Type: text/event-stream\r\n",
        "Cache-Control: no-cache\r\n",
        "X-Accel-Buffering: no\r\n",
        "Connection: close\r\n",
        "Transfer-Encoding: chunked\r\n\r\n",
    );
    if req.stream.write_all(hdr.as_bytes()).is_err() || req.stream.flush().is_err() {
        return 0;
    }
    let mut g = sse_conns().lock().unwrap_or_else(|e| e.into_inner());
    for (idx, slot) in g.iter_mut().enumerate().skip(1) {
        if slot.is_none() {
            *slot = Some(SseConn { stream: req.stream, open: true });
            return idx as u64;
        }
    }
    let id = g.len() as u64;
    g.push(Some(SseConn { stream: req.stream, open: true }));
    id
}

fn format_sse_frame(event: &str, data: &str) -> String {
    let mut payload = String::with_capacity(event.len() + data.len() + 32);
    if !event.is_empty() {
        payload.push_str("event: ");
        payload.push_str(event);
        payload.push('\n');
    }
    for line in data.split('\n') {
        payload.push_str("data: ");
        payload.push_str(line.trim_end_matches('\r'));
        payload.push('\n');
    }
    payload.push('\n');
    format!("{:x}\r\n{payload}\r\n", payload.len())
}

pub fn sse_send(sh: u64, event: &str, data: &str) -> bool {
    let chunk = format_sse_frame(event, data);
    let mut g = sse_conns().lock().unwrap_or_else(|e| e.into_inner());
    let Some(slot) = g.get_mut(sh as usize) else { return false; };
    let Some(conn) = slot.as_mut() else { return false; };
    if !conn.open { return false; }
    if conn.stream.write_all(chunk.as_bytes()).is_err() || conn.stream.flush().is_err() {
        conn.open = false;
        *slot = None;
        return false;
    }
    true
}

pub fn sse_close(sh: u64) -> bool {
    let taken = sse_conns().lock().unwrap_or_else(|e| e.into_inner()).get_mut(sh as usize).and_then(Option::take);
    let Some(mut conn) = taken else { return false; };
    if conn.open {
        let _ = conn.stream.write_all(b"0\r\n\r\n");
        let _ = conn.stream.flush();
        let _ = conn.stream.shutdown(std::net::Shutdown::Write);
    }
    true
}

pub fn sse_is_open(sh: u64) -> bool {
    sse_conns().lock().unwrap_or_else(|e| e.into_inner()).get(sh as usize).is_some_and(|o| o.as_ref().is_some_and(|c| c.open))
}

pub(super) fn dispatch_sse(op: u64, args_ptr: usize, rets_ptr: usize) -> Option<u64> {
    let a = |i: usize| read_arg(args_ptr, i);
    match op {
        x if x == RtOp::HttpReqStartSse as u64 => Some(start_sse(a(0) as usize)),
        x if x == RtOp::HttpSseSend as u64 => {
            let ev = slice_to_str(a(1), a(2));
            let dt = slice_to_str(a(3), a(4));
            Some(u64::from(sse_send(a(0), ev, dt)))
        }
        x if x == RtOp::HttpSseClose as u64 => Some(u64::from(sse_close(a(0)))),
        x if x == RtOp::HttpSseIsOpen as u64 => Some(u64::from(sse_is_open(a(0)))),
        x if x == RtOp::HttpSsePipePost as u64 => {
            let (url, hdrs) = (slice_to_str(a(1), a(2)), slice_to_str(a(3), a(4)));
            let (body, tmo) = (slice_to_str(a(5), a(6)), a(7) as i64);
            let out = super::sse_proxy::pipe_sse_post(a(0), url, hdrs, body, tmo);
            let (p, l) = alloc_rt_str(out);
            write_ret(rets_ptr, 0, p);
            write_ret(rets_ptr, 1, l);
            Some(0)
        }
        _ => None,
    }
}
