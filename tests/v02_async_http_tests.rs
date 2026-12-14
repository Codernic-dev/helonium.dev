// SPDX-License-Identifier: Apache-2.0

mod common;

use std::net::{Ipv4Addr, TcpListener};
use helonium::codegen::{jit, Target};
use helonium::{check_source, run_source_jit};

const V02_ASYNC_HTTP_SRC: &str = r#"
fn str_worker(prefix: str, n: i64, ch: Channel<str>) -> str {
    let msg = prefix + ":" + to_str(n * 2);
    ch.send(msg);
    msg
}

fn http_client_job(url: str) -> i64 {
    async::sleep_ms(5);
    let r1 = http::post_json(url + "/echo?tag=v2", "{\"count\":21}");
    assert_eq(r1.status(), 200);
    let j1 = json::parse(r1.body());
    assert_eq(j1.get_str("tag"), "v2");
    j1.get_i64("doubled")
}

fn main() -> i64 {
    let ch: Channel<str> = Channel::new();
    let t = spawn(str_worker("job", 21, ch));
    assert_eq(ch.recv(), "job:42");
    assert_eq(t.await(), "job:42");
    let srv = Server::bind("__ADDR__");
    let cli = spawn(http_client_job("__URL__"));
    let req = srv.accept();
    assert_eq(req.method(), "POST");
    assert_eq(req.path(), "/echo");
    let tag = req.query("tag");
    let body = json::parse(req.body());
    let doubled = body.get_i64("count") * 2;
    let mut out = json::object();
    out.set_str("tag", tag);
    out.set_i64("doubled", doubled);
    req.respond_json(200, out.stringify());
    let res = cli.await();
    assert_eq(res, 42);
    srv.close();
    0
}
"#;

#[test]
fn v02_async_spawn_channels_and_http_roundtrip() {
    let listener = TcpListener::bind((Ipv4Addr::LOCALHOST, 0)).expect("bind ephemeral port");
    let addr = listener.local_addr().expect("local_addr").to_string();
    drop(listener);
    let url = format!("http://{addr}");
    let src = V02_ASYNC_HTTP_SRC.replace("__ADDR__", &addr).replace("__URL__", &url);
    let _guard = common::JIT_ARGS_LOCK.lock().unwrap_or_else(|e| e.into_inner());
    let res = run_source_jit(&src, vec!["http_async.hl".to_string()]);
    let code = match res { Ok((_, c)) => c, Err(e) => panic!("{:?}", e) };
    assert_eq!(code, 0);
}

fn assert_check_error(src: &str, expected_code: &str) {
    let diags = match check_source(src) {
        Err(d) => d,
        Ok(_) => panic!("expected check failure for {}", expected_code),
    };
    assert!(diags.iter().any(|d| d.code == expected_code));
}

#[test]
fn v02_stdlib_borrow_checker_and_send_safety() {
    let s_db = "fn main() { let db = Db::open(\":memory:\"); db.close(); let _r = db.query(\"SELECT 1\"); }";
    assert_check_error(s_db, "E0382");

    let s_vec = "fn main() { let v: Vec<i64> = Vec::new(); v.push(1); }";
    assert_check_error(s_vec, "E0596");

    let s_spawn = "fn bad_task(r: &i64) -> i64 { *r }\nfn main() { let local_val = 99; let _t = spawn(bad_task(&local_val)); }";
    assert_check_error(s_spawn, "E0597");

    let s_worker = "fn worker(x: i64) -> i64 { x + 1 }\nfn main() { let t = spawn(worker(41)); println(t.await()); }";
    let (_, ir) = match check_source(s_worker) { Ok(r) => r, Err(e) => panic!("{:?}", e) };
    let linux_blob = jit::emit_hosted_blob(&ir, Target::LinuxX64).unwrap_or_default();
    let win_blob = jit::emit_hosted_blob(&ir, Target::WindowsX64).unwrap_or_default();
    assert!(linux_blob.len() > 64);
    assert!(win_blob.len() > 64);
}
