// SPDX-License-Identifier: Apache-2.0

use std::io::{Read, Write};
use std::net::TcpStream;
use std::time::Duration;

use super::server::take_req_slot;
use super::ws_codec::{frame_encode_text, ws_accept_key};
use super::ws_session::insert_tcp_session;

pub fn upgrade_ws_req(rh: usize) -> u64 {
    let Some(mut req) = take_req_slot(rh) else { return 0; };
    let key = req.headers.get("sec-websocket-key").cloned().unwrap_or_default();
    if key.is_empty() {
        return 0;
    }
    let accept = ws_accept_key(&key);
    let handshake = format!(
        "HTTP/1.1 101 Switching Protocols\r\nUpgrade: websocket\r\nConnection: Upgrade\r\nSec-WebSocket-Accept: {accept}\r\n\r\n"
    );
    if req.stream.write_all(handshake.as_bytes()).is_err() || req.stream.flush().is_err() {
        return 0;
    }
    let _ = req.stream.set_read_timeout(Some(Duration::from_secs(30)));
    let _ = req.stream.set_write_timeout(Some(Duration::from_secs(10)));
    insert_tcp_session(req.stream)
}

pub(super) fn send_tcp_frame(stream: &mut TcpStream, msg: &str) -> bool {
    let frame = frame_encode_text(msg, false);
    stream.write_all(&frame).is_ok() && stream.flush().is_ok()
}

pub(super) fn recv_tcp_frame(stream: &mut TcpStream) -> Option<String> {
    let mut hdr = [0u8; 2];
    stream.read_exact(&mut hdr).ok()?;
    let opcode = hdr[0] & 0x0f;
    if opcode == 0x8 {
        return None;
    }
    let masked = (hdr[1] & 0x80) != 0;
    let raw_len = hdr[1] & 0x7f;
    let len = read_ext_len(stream, raw_len)?;
    if len > 16 * 1024 * 1024 {
        return None;
    }
    let mask = if masked {
        let mut m = [0u8; 4];
        stream.read_exact(&mut m).ok()?;
        Some(m)
    } else {
        None
    };
    let mut payload = vec![0u8; len];
    if len > 0 {
        stream.read_exact(&mut payload).ok()?;
    }
    if let Some(m) = mask {
        for (i, b) in payload.iter_mut().enumerate() {
            *b ^= m[i & 3];
        }
    }
    Some(String::from_utf8_lossy(&payload).into_owned())
}

fn read_ext_len(stream: &mut TcpStream, raw_len: u8) -> Option<usize> {
    if raw_len < 126 {
        return Some(raw_len as usize);
    }
    if raw_len == 126 {
        let mut b = [0u8; 2];
        stream.read_exact(&mut b).ok()?;
        return Some(u16::from_be_bytes(b) as usize);
    }
    let mut b = [0u8; 8];
    stream.read_exact(&mut b).ok()?;
    Some(u64::from_be_bytes(b) as usize)
}
