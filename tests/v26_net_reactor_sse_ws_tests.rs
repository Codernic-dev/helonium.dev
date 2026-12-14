// SPDX-License-Identifier: Apache-2.0

mod common;

use helonium::run_source_jit;
use std::io::{Read, Write};
use std::net::{TcpListener, TcpStream};
use std::thread;
use std::time::Duration;

fn free_addr() -> String {
    let l = TcpListener::bind("127.0.0.1:0").expect("bind ephemeral");
    l.local_addr().expect("local_addr").to_string()
}

fn connect_retry(addr: &str) -> TcpStream {
    for _ in 0..80 {
        if let Ok(s) = TcpStream::connect(addr) {
            let _ = s.set_read_timeout(Some(Duration::from_secs(5)));
            return s;
        }
        thread::sleep(Duration::from_millis(25));
    }
    panic!("timeout connecting to {addr}");
}

fn jit_ok(src: &str) -> i32 {
    let _g = common::JIT_ARGS_LOCK.lock().unwrap_or_else(|e| e.into_inner());
    match run_source_jit(src, vec![]) {
        Ok((_, code)) => code,
        Err(d) => panic!("JIT compile error: {d:?}"),
    }
}

fn read_http_resp(s: &mut TcpStream) -> String {
    let mut buf = Vec::new();
    let mut tmp = [0u8; 512];
    for _ in 0..1024 {
        let n = s.read(&mut tmp).expect("read http resp");
        assert!(n > 0, "eof before full http resp");
        buf.extend_from_slice(&tmp[..n]);
        let st = String::from_utf8_lossy(&buf);
        if let Some(end) = st.find("\r\n\r\n") {
            let cl = st[..end].lines().find_map(|l| {
                let (k, v) = l.split_once(':')?;
                if k.trim().eq_ignore_ascii_case("content-length") { v.trim().parse::<usize>().ok() } else { None }
            }).unwrap_or(0);
            if buf.len() >= end + 4 + cl { return st.into_owned(); }
        }
    }
    panic!("exceeded max HTTP response read iterations");
}

#[test]
fn test_sse_chunked_streaming_across_spawn() {
    let addr = free_addr();
    let client = thread::spawn({
        let a = addr.clone();
        move || {
            let mut s = connect_retry(&a);
            s.write_all(b"GET /stream HTTP/1.1\r\nHost: localhost\r\nConnection: close\r\n\r\n").unwrap();
            let mut raw = String::new();
            let mut buf = [0u8; 512];
            while !raw.contains("0\r\n\r\n") {
                match s.read(&mut buf) {
                    Ok(0) | Err(_) => break,
                    Ok(n) => raw.push_str(&String::from_utf8_lossy(&buf[..n])),
                }
            }
            let mut stop = connect_retry(&a);
            stop.write_all(b"GET /stop HTTP/1.1\r\nHost: localhost\r\nConnection: close\r\n\r\n").unwrap();
            let mut tmp = [0u8; 64];
            let _ = stop.read(&mut tmp);
            assert!(raw.contains("text/event-stream"), "missing SSE content-type: {raw}");
            assert!(raw.contains("Transfer-Encoding: chunked"), "missing chunked hdr: {raw}");
            assert!(raw.contains("event: delta\ndata: tok1\n\n"), "missing first SSE event: {raw}");
            assert!(raw.contains("event: done\ndata: [DONE]\n\n"), "missing done SSE event: {raw}");
        }
    });
    let src = format!(
        r#"
fn main() -> i64 {{
    let srv = Server::bind("{addr}");
    let stop_srv = srv.clone();
    srv.accept_pooled(2, move |req: Request| {{
        if req.path() == "/stop" {{
            req.respond_text(200, "ok");
            stop_srv.close();
            return;
        }}
        let sse = req.start_sse();
        let t = spawn(move || -> i64 {{
            let _ = sse.send("delta", "tok1");
            let _ = sse.send("done", "[DONE]");
            let _ = sse.close();
            0
        }});
        let _ = t.await();
    }});
    0
}}
"#
    );
    assert_eq!(jit_ok(&src), 0);
    client.join().unwrap();
}

#[test]
fn test_ws_upgrade_real_tcp_echo() {
    let addr = free_addr();
    let client = thread::spawn({
        let a = addr.clone();
        move || {
            let mut s = connect_retry(&a);
            s.write_all(
                b"GET /ws HTTP/1.1\r\nHost: localhost\r\nUpgrade: websocket\r\nConnection: Upgrade\r\nSec-WebSocket-Key: dGhlIHNhbXBsZSBub25jZQ==\r\nSec-WebSocket-Version: 13\r\n\r\n",
            ).unwrap();
            let mut hdr_buf = [0u8; 512];
            let n = s.read(&mut hdr_buf).unwrap();
            let hdr = String::from_utf8_lossy(&hdr_buf[..n]);
            assert!(hdr.contains("101 Switching Protocols"), "missing 101: {hdr}");
            assert!(hdr.contains("s3pPLMBiTxaQ9kYGzzhZRbK+xOo="), "bad accept key: {hdr}");
            let frame = [0x81u8, 0x84, 1, 2, 3, 4, b'p' ^ 1, b'i' ^ 2, b'n' ^ 3, b'g' ^ 4];
            s.write_all(&frame).unwrap();
            let mut r = [0u8; 64];
            let rn = s.read(&mut r).unwrap();
            assert!(rn >= 2 + 9, "expected server echo frame, got {rn}");
            assert_eq!(&r[2..rn], b"echo:ping");
            let mut stop = connect_retry(&a);
            stop.write_all(b"GET /stop HTTP/1.1\r\nHost: localhost\r\nConnection: close\r\n\r\n").unwrap();
        }
    });
    let src = format!(
        r#"
fn main() -> i64 {{
    let srv = Server::bind("{addr}");
    let stop_srv = srv.clone();
    srv.accept_pooled(2, move |req: Request| {{
        if req.path() == "/stop" {{ req.respond_text(200, "ok"); stop_srv.close(); return; }}
        let ws = req.upgrade_ws();
        if ws > 0 {{
            let msg = ws::recv(ws);
            let _ = ws::send(ws, "echo:" + msg);
            let _ = ws::close(ws);
        }}
    }});
    0
}}
"#
    );
    assert_eq!(jit_ok(&src), 0);
    client.join().unwrap();
}

#[test]
fn test_epoll_reactor_multiplexing_and_outbound_client_pool() {
    let addr = free_addr();
    let client = thread::spawn({
        let a = addr.clone();
        move || {
            let mut conns: Vec<TcpStream> = (0..12).map(|_| connect_retry(&a)).collect();
            for round in 0..2 {
                for s in &mut conns {
                    s.write_all(b"GET /ping HTTP/1.1\r\nHost: localhost\r\nConnection: keep-alive\r\n\r\n").unwrap();
                    let resp = read_http_resp(s);
                    assert!(resp.contains("200 OK") && resp.contains("pong"), "round {round} failed: {resp}");
                }
            }
            drop(conns);
            let mut stop = connect_retry(&a);
            stop.write_all(b"GET /stop HTTP/1.1\r\nHost: localhost\r\nConnection: close\r\n\r\n").unwrap();
        }
    });
    let src = format!(
        r#"
fn main() -> i64 {{
    let srv = Server::bind("{addr}");
    let stop_srv = srv.clone();
    let t = spawn(move || -> i64 {{
        srv.accept_pooled(2, move |req: Request| {{
            if req.path() == "/stop" {{ req.respond_text(200, "bye"); stop_srv.close(); return; }}
            req.respond_text(200, "pong");
        }});
        0
    }});
    let r1 = http::get("http://{addr}/ping");
    let pooled = http::pool_stats();
    let r2 = http::get("http://{addr}/ping");
    let _ = t.await();
    if r1.status() == 200 && r2.status() == 200 && pooled >= 1 {{ 0 }} else {{ 1 }}
}}
"#
    );
    assert_eq!(jit_ok(&src), 0);
    client.join().unwrap();
}
