// SPDX-License-Identifier: Apache-2.0

mod common;

use helonium::{check_source, run_source_jit};
use std::io::{Read, Write};
use std::net::{TcpListener, TcpStream};
use std::thread;
use std::time::Duration;

fn jit_ok(src: &str) -> i32 {
    let _g = common::JIT_ARGS_LOCK.lock().unwrap_or_else(|e| e.into_inner());
    match run_source_jit(src, vec![]) {
        Ok((_, code)) => code,
        Err(diags) => panic!("expected clean JIT run, got diagnostics: {diags:?}"),
    }
}

fn read_http_response(stream: &mut TcpStream) -> String {
    let mut buf = Vec::new();
    let mut chunk = [0u8; 1024];
    for _ in 0..1024 {
        let n = stream.read(&mut chunk).expect("read http response");
        assert!(n > 0, "unexpected EOF before complete HTTP response");
        buf.extend_from_slice(&chunk[..n]);
        let s = String::from_utf8_lossy(&buf);
        if let Some(hdr_end) = s.find("\r\n\r\n") {
            let cl = parse_content_length(&s[..hdr_end]);
            if buf.len() >= hdr_end + 4 + cl {
                return s.into_owned();
            }
        }
    }
    panic!("exceeded max HTTP response read iterations");
}

fn parse_content_length(headers: &str) -> usize {
    headers
        .lines()
        .find_map(|line| {
            let (k, v) = line.split_once(':')?;
            if k.trim().eq_ignore_ascii_case("content-length") {
                v.trim().parse::<usize>().ok()
            } else {
                None
            }
        })
        .unwrap_or(0)
}

#[test]
fn test_service_mut_dyn_port_in_shared_across_spawn() {
    let src = r#"
port CounterPort {
    fn inc(&mut self, delta: i64) -> i64;
    fn read(&self) -> i64;
}

struct MemCounter { total: i64 }

impl CounterPort for MemCounter {
    fn inc(&mut self, delta: i64) -> i64 {
        self.total = self.total + delta;
        self.total
    }
    fn read(&self) -> i64 { self.total }
}

service BuilderSvc {
    inject counter: &mut CounterPort
}

impl BuilderSvc {
    fn bump(&mut self, delta: i64) -> i64 { self.counter.inc(delta) }
    fn get_total(&self) -> i64 { self.counter.read() }
}

fn main() -> i64 {
    let mut raw = MemCounter { total: 10 };
    let svc = Shared::new(BuilderSvc::wire(&mut raw));
    let s1 = svc.clone();
    let s2 = svc.clone();
    let t1 = spawn(move || -> i64 { s1.with(|s: &mut BuilderSvc| -> i64 { s.bump(5) }) });
    let t2 = spawn(move || -> i64 { s2.with(|s: &mut BuilderSvc| -> i64 { s.bump(7) }) });
    let _ = t1.await();
    let _ = t2.await();
    let total = svc.with(|s: &mut BuilderSvc| -> i64 { s.get_total() });
    if total == 22 { 0 } else { 1 }
}
"#;
    assert_eq!(jit_ok(src), 0);
}

fn spawn_keepalive_client(addr: String) -> thread::JoinHandle<()> {
    thread::spawn(move || {
        let mut stream = None;
        for _ in 0..80 {
            if let Ok(s) = TcpStream::connect(&addr) {
                stream = Some(s);
                break;
            }
            thread::sleep(Duration::from_millis(25));
        }
        let mut s = stream.expect("connect to pooled keep-alive server");
        s.set_read_timeout(Some(Duration::from_secs(5))).ok();
        for _ in 0..3 {
            s.write_all(b"GET /ping HTTP/1.1\r\nHost: localhost\r\nConnection: keep-alive\r\n\r\n")
                .expect("write keep-alive request");
            let resp = read_http_response(&mut s);
            assert!(resp.contains("200 OK"), "expected 200 OK, got: {resp}");
            assert!(resp.to_ascii_lowercase().contains("connection: keep-alive"), "missing keep-alive header: {resp}");
        }
        s.write_all(b"GET /stop HTTP/1.1\r\nHost: localhost\r\nConnection: close\r\n\r\n")
            .expect("write /stop");
        let stop_resp = read_http_response(&mut s);
        assert!(stop_resp.contains("stopping"), "expected stopping body, got: {stop_resp}");
    })
}

#[test]
fn test_accept_pooled_http11_keepalive_with_shared_service() {
    let listener = TcpListener::bind("127.0.0.1:0").expect("bind ephemeral port");
    let addr = listener.local_addr().expect("local_addr").to_string();
    drop(listener);
    let client = spawn_keepalive_client(addr.clone());
    let src = format!(
        r#"
port StorePort {{
    fn record_hit(&mut self) -> i64;
    fn hits(&self) -> i64;
}}
struct DbAdapter {{ n: i64 }}
impl StorePort for DbAdapter {{
    fn record_hit(&mut self) -> i64 {{ self.n = self.n + 1; self.n }}
    fn hits(&self) -> i64 {{ self.n }}
}}
service HttpApp {{
    inject store: &mut StorePort
}}
impl HttpApp {{
    fn hit(&mut self) -> i64 {{ self.store.record_hit() }}
    fn count(&self) -> i64 {{ self.store.hits() }}
}}
fn main() -> i64 {{
    let mut adapter = DbAdapter {{ n: 0 }};
    let app = Shared::new(HttpApp::wire(&mut adapter));
    let srv = Server::bind("{addr}");
    let srv_stop = srv.clone();
    let app_srv = app.clone();
    srv.accept_pooled(4, move |req: Request| {{
        if req.path() == "/stop" {{
            req.respond_text(200, "stopping");
            srv_stop.close();
            return;
        }}
        let _ = app_srv.with(|a: &mut HttpApp| -> i64 {{ a.hit() }});
        req.respond_json(200, "{{\"ok\":true}}");
    }});
    let total = app.with(|a: &mut HttpApp| -> i64 {{ a.count() }});
    if total == 3 {{ 0 }} else {{ 1 }}
}}
"#
    );
    let exit_code = jit_ok(&src);
    client.join().expect("client thread join");
    assert_eq!(exit_code, 0);
}

#[test]
fn test_rejects_shared_service_with_non_send_port_impl_in_spawn() {
    let src = r#"
port UnsafePort { fn ping(&self) -> i64; }
struct LocalBorrow { ptr: &mut i64 }
impl UnsafePort for LocalBorrow { fn ping(&self) -> i64 { 1 } }
service BadSvc { inject p: &UnsafePort }
fn main() -> i64 {
    let mut x = 1;
    let b = LocalBorrow { ptr: &mut x };
    let sh = Shared::new(BadSvc::wire(&b));
    let sh2 = sh.clone();
    let t = spawn(move || -> i64 { sh2.with(|_s: &mut BadSvc| -> i64 { 1 }) });
    t.await()
}
"#;
    let diags = match check_source(src) {
        Ok(_) => panic!("expected E0597 for !Send DynPort impl"),
        Err(d) => d,
    };
    assert!(diags.iter().any(|d| d.code == "E0597"), "expected E0597, got: {diags:?}");
}
