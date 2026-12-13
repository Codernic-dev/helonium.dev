// SPDX-License-Identifier: Apache-2.0

mod common;

use std::io::{BufRead, BufReader, Read, Write};
use std::net::{TcpListener, TcpStream};
use std::time::Duration;

use helonium::run_source_jit;

fn read_http_msg(reader: &mut BufReader<TcpStream>) -> (String, String, String) {
    let mut status_line = String::new();
    let _ = reader.read_line(&mut status_line);
    let mut conn_hdr = String::new();
    let mut content_len = 0usize;
    loop {
        let mut line = String::new();
        if reader.read_line(&mut line).unwrap_or(0) == 0 { break; }
        let trimmed = line.trim_end_matches(&['\r', '\n'][..]);
        if trimmed.is_empty() { break; }
        if let Some((k, v)) = trimmed.split_once(':') {
            if k.trim().eq_ignore_ascii_case("content-length") {
                content_len = v.trim().parse().unwrap_or(0);
            } else if k.trim().eq_ignore_ascii_case("connection") {
                conn_hdr = v.trim().to_ascii_lowercase();
            }
        }
    }
    let mut body = vec![0u8; content_len];
    if content_len > 0 { let _ = reader.read_exact(&mut body); }
    (status_line, conn_hdr, String::from_utf8_lossy(&body).into_owned())
}

#[test]
fn test_task_await_timeout_ms() {
    let src = r#"
struct JobOut { id: i64, label: str }

fn main() -> i64 {
    let t_slow = spawn(move || -> JobOut {
        async::sleep_ms(60);
        JobOut { id: 42, label: "done" }
    });
    let r_zero = t_slow.await_timeout_ms(0);
    if r_zero.is_some() { return 2; }
    let r_early = t_slow.await_timeout_ms(5);
    if r_early.is_some() { return 3; }
    let r_late = t_slow.await_timeout_ms(2000);
    if r_late.is_none() { return 4; }
    let out = r_late.unwrap_or(JobOut { id: 0, label: "" });
    let t_num = spawn(move || -> i64 { 77 });
    let t_str = spawn(move || -> str { "ok" });
    let n_opt = t_num.await_timeout_ms(1000);
    let s_opt = t_str.await_timeout_ms(1000);
    if out.id == 42 && out.label == "done" && n_opt.unwrap_or(0) == 77 && s_opt.unwrap_or("") == "ok" {
        0
    } else { 1 }
}
"#;
    let _g = common::JIT_ARGS_LOCK.lock().unwrap_or_else(|e| e.into_inner());
    let (_, code) = run_source_jit(src, vec![]).expect("expected clean JIT run");
    assert_eq!(code, 0);
}

#[test]
fn test_http_keep_alive_connection_reuse() {
    let src = r#"
struct HitCount { n: i64 }

fn main() -> i64 {
    let srv = Server::bind("127.0.0.1:0");
    let addr = srv.local_addr();
    let stop_srv = srv.clone();
    let hits = Shared::new(HitCount { n: 0 });
    let h_srv = hits.clone();
    let wt = spawn(move || {
        srv.serve_workers(2, move |req: Request| {
            if req.path() == "/stop" {
                req.respond_text(200, "bye");
                stop_srv.close();
                return;
            }
            let c = h_srv.with(|st: &mut HitCount| -> i64 { st.n = st.n + 1; st.n });
            req.respond_json(200, "{\"hit\":" + to_str(c) + "}");
        });
    });
    let _ = http::post_json(cli::arg(0), addr);
    let _ = wt.await();
    if hits.get().n == 2 { 0 } else { 1 }
}
"#;
    let notify = TcpListener::bind("127.0.0.1:0").expect("bind notify");
    let notify_url = format!("http://{}/ready", notify.local_addr().unwrap());
    let _g = common::JIT_ARGS_LOCK.lock().unwrap_or_else(|e| e.into_inner());
    std::thread::scope(|s| {
        let jit_th = s.spawn(|| run_source_jit(src, vec![notify_url]));
        let (mut ns, _) = notify.accept().expect("accept notify");
        let _ = ns.set_read_timeout(Some(Duration::from_secs(5)));
        let mut nr = BufReader::new(ns.try_clone().unwrap());
        let (_, _, addr) = read_http_msg(&mut nr);
        let _ = ns.write_all(b"HTTP/1.1 200 OK\r\nContent-Length: 2\r\nConnection: close\r\n\r\nok");
        drop(ns);

        let conn = TcpStream::connect(addr.trim()).expect("connect keep-alive server");
        let _ = conn.set_read_timeout(Some(Duration::from_secs(5)));
        let mut reader = BufReader::new(conn.try_clone().unwrap());
        let mut writer = conn;
        writer.write_all(b"GET /ping HTTP/1.1\r\nHost: localhost\r\n\r\n").unwrap();
        let (s1, c1, b1) = read_http_msg(&mut reader);
        assert!(s1.contains("200 OK") && c1 == "keep-alive" && b1 == "{\"hit\":1}", "{s1} {c1} {b1}");

        writer.write_all(b"GET /ping HTTP/1.1\r\nHost: localhost\r\n\r\n").unwrap();
        let (s2, c2, b2) = read_http_msg(&mut reader);
        assert!(s2.contains("200 OK") && c2 == "keep-alive" && b2 == "{\"hit\":2}", "{s2} {c2} {b2}");

        writer.write_all(b"GET /stop HTTP/1.1\r\nHost: localhost\r\nConnection: close\r\n\r\n").unwrap();
        let (s3, c3, b3) = read_http_msg(&mut reader);
        assert!(s3.contains("200 OK") && c3 == "close" && b3 == "bye", "{s3} {c3} {b3}");

        let mut eof_buf = [0u8; 8];
        assert_eq!(reader.read(&mut eof_buf).unwrap_or(0), 0);
        let (_, code) = jit_th.join().unwrap().expect("clean JIT run");
        assert_eq!(code, 0);
    });
}
