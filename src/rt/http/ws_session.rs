// SPDX-License-Identifier: Apache-2.0

use std::collections::VecDeque;
use std::net::TcpStream;
use std::sync::{Mutex, OnceLock};

use crate::rt::alloc_rt_str;
use crate::rt::bytes_rt::{alloc_bytes_buf, with_bytes_buf};
use crate::rt::ffi::{read_arg, slice_to_str, write_ret};
use crate::rt::http::ws_codec::{frame_decode_text, frame_encode_text, ws_accept_key};
use crate::rt::http::ws_upgrade::{recv_tcp_frame, send_tcp_frame};
use crate::rt::RtOp;

pub struct WsSession {
    pub url: String,
    pub queue: VecDeque<Vec<u8>>,
    pub closed: bool,
    pub tcp: Option<TcpStream>,
}

pub(super) fn insert_tcp_session(stream: TcpStream) -> u64 {
    let mut g = ws_sessions().lock().unwrap_or_else(|e| e.into_inner());
    let id = g.len() as u64;
    g.push(Some(WsSession {
        url: "ws://upgraded".to_string(),
        queue: VecDeque::new(),
        closed: false,
        tcp: Some(stream),
    }));
    id
}

static WS_SESSIONS: OnceLock<Mutex<Vec<Option<WsSession>>>> = OnceLock::new();

fn ws_sessions() -> &'static Mutex<Vec<Option<WsSession>>> {
    WS_SESSIONS.get_or_init(|| {
        let mut v = Vec::with_capacity(16);
        v.push(None);
        Mutex::new(v)
    })
}

pub fn dispatch_ws_open(args_ptr: usize) -> u64 {
    let url = slice_to_str(read_arg(args_ptr, 0), read_arg(args_ptr, 1));
    let mut g = ws_sessions().lock().unwrap_or_else(|e| e.into_inner());
    let id = g.len() as i64;
    g.push(Some(WsSession {
        url: url.to_string(),
        queue: VecDeque::new(),
        closed: false,
        tcp: None,
    }));
    id as u64
}

pub fn dispatch_ws_send(args_ptr: usize) -> u64 {
    let conn = read_arg(args_ptr, 0) as usize;
    let msg = slice_to_str(read_arg(args_ptr, 1), read_arg(args_ptr, 2));
    let mut g = ws_sessions().lock().unwrap_or_else(|e| e.into_inner());
    let Some(Some(sess)) = g.get_mut(conn) else { return 0; };
    if sess.closed { return 0; }
    if let Some(ref mut tcp) = sess.tcp {
        if send_tcp_frame(tcp, msg) { return 1; }
        sess.closed = true;
        return 0;
    }
    sess.queue.push_back(frame_encode_text(msg, true));
    1
}

pub fn dispatch_ws_recv(args_ptr: usize, rets_ptr: usize) -> u64 {
    let conn = read_arg(args_ptr, 0) as usize;
    let tcp_clone = {
        let mut g = ws_sessions().lock().unwrap_or_else(|e| e.into_inner());
        if let Some(Some(sess)) = g.get_mut(conn) {
            if sess.closed { None }
            else if let Some(ref tcp) = sess.tcp { tcp.try_clone().ok() }
            else {
                let msg = sess.queue.pop_front().map(|f| frame_decode_text(&f)).unwrap_or_default();
                let (p, l) = alloc_rt_str(msg);
                write_ret(rets_ptr, 0, p); write_ret(rets_ptr, 1, l);
                return 0;
            }
        } else { None }
    };
    let msg = tcp_clone.and_then(|mut s| recv_tcp_frame(&mut s)).unwrap_or_default();
    let (p, l) = alloc_rt_str(msg);
    write_ret(rets_ptr, 0, p);
    write_ret(rets_ptr, 1, l);
    0
}

pub fn dispatch_ws_close(args_ptr: usize) -> u64 {
    let conn = read_arg(args_ptr, 0) as usize;
    let mut g = ws_sessions().lock().unwrap_or_else(|e| e.into_inner());
    if let Some(slot) = g.get_mut(conn) {
        if let Some(sess) = slot.as_mut() {
            sess.closed = true;
            sess.queue.clear();
            1u64
        } else {
            0u64
        }
    } else {
        0u64
    }
}

pub fn dispatch_ws(op: u64, args_ptr: usize, rets_ptr: usize) -> Option<u64> {
    match op {
        x if x == RtOp::WsAcceptKey as u64 => {
            let key = slice_to_str(read_arg(args_ptr, 0), read_arg(args_ptr, 1));
            let acc = ws_accept_key(key);
            let (p, l) = alloc_rt_str(acc);
            write_ret(rets_ptr, 0, p);
            write_ret(rets_ptr, 1, l);
            Some(0)
        }
        x if x == RtOp::WsFrameEncode as u64 => {
            let msg = slice_to_str(read_arg(args_ptr, 0), read_arg(args_ptr, 1));
            let masked = read_arg(args_ptr, 2) != 0;
            let frame = frame_encode_text(msg, masked);
            let b_handle = alloc_bytes_buf(frame);
            Some(b_handle)
        }
        x if x == RtOp::WsFrameDecode as u64 => {
            let b_handle = read_arg(args_ptr, 0);
            let text = with_bytes_buf(b_handle, frame_decode_text).unwrap_or_default();
            let (p, l) = alloc_rt_str(text);
            write_ret(rets_ptr, 0, p);
            write_ret(rets_ptr, 1, l);
            Some(0)
        }
        x if x == RtOp::WsChannelOpen as u64 => Some(dispatch_ws_open(args_ptr)),
        x if x == RtOp::WsSend as u64 => Some(dispatch_ws_send(args_ptr)),
        x if x == RtOp::WsRecv as u64 => Some(dispatch_ws_recv(args_ptr, rets_ptr)),
        x if x == RtOp::WsClose as u64 => Some(dispatch_ws_close(args_ptr)),
        _ => None,
    }
}
