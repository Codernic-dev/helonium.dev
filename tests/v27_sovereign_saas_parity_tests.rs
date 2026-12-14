// SPDX-License-Identifier: Apache-2.0

mod common;

use std::io::{Read, Write};
use std::net::{TcpListener, TcpStream};
use std::path::Path;
use std::process::Command;
use std::sync::{Arc, Mutex};
use std::thread;
use helonium::run_source_jit;

fn run_helo(cwd: &Path, args: &[&str]) -> (i32, String, String) {
    let out = Command::new(env!("CARGO_BIN_EXE_helo"))
        .current_dir(cwd)
        .args(args)
        .output()
        .expect("run helo failed");
    (
        out.status.code().unwrap_or(-1),
        String::from_utf8_lossy(&out.stdout).into_owned(),
        String::from_utf8_lossy(&out.stderr).into_owned(),
    )
}

fn write_sample_saas_project(dir: &Path) {
    let _ = std::fs::create_dir_all(dir.join("src/domain"));
    let _ = std::fs::create_dir_all(dir.join("src/ports"));
    let _ = std::fs::create_dir_all(dir.join("src/adapters"));
    let _ = std::fs::write(
        dir.join("codernic-manifest.json"),
        "{\"schema\":\"https://codernic.dev/schemas/manifest-v2.json\",\"name\":\"easydivorce_core\",\"version\":\"2.0.0\",\"package_type\":\"application\",\"capabilities\":[\"net\",\"rng\",\"time\",\"sys\",\"db\"]}\n",
    );
    let _ = std::fs::write(
        dir.join("src/domain/calc.hl"),
        "pub fn build_summary(title: str) -> Bytes {\n    doc::pdf_render_text(title, \"Swiss convention summary line 1\")\n}\n",
    );
    let _ = std::fs::write(
        dir.join("src/ports/gateway.hl"),
        "pub port AuditPort {\n    fn emit_nonce(&self) -> i64;\n}\n",
    );
    let _ = std::fs::write(
        dir.join("src/adapters/stripe.hl"),
        "use ports::gateway::AuditPort;\npub struct StripeAdapter { pub env_key: str }\n#[capabilities(net, rng, time)]\nimpl AuditPort for StripeAdapter {\n    fn emit_nonce(&self) -> i64 { let b = crypto::random_bytes(8); b.len() + time::now_unix_ms() - time::now_unix_ms() }\n}\n#[capabilities(rng, sys)]\npub fn read_sys_nonce() -> i64 { let _a = sys::host_arch(); crypto::random_bytes(16).len() }\n#[capabilities(db)]\npub fn rls_probe() -> i64 { let p = pg::pool_connect(\"pg://memory\", 2); pg::with_rls_tx(p, \"t-1\", \"a-1\", |_tx: i64| -> i64 { 1 }) }\n",
    );
    let _ = std::fs::write(
        dir.join("src/main.hl"),
        "use domain::calc;\nuse ports::gateway::AuditPort;\nuse adapters::stripe::StripeAdapter;\nuse adapters::stripe::read_sys_nonce;\nuse adapters::stripe::rls_probe;\n#[capabilities(net, rng, time, sys, db)]\nfn main() -> i64 {\n    let ad = StripeAdapter { env_key: \"ok\" };\n    let pdf = calc::build_summary(\"EasyDivorce\");\n    assert_eq(ad.emit_nonce(), 8);\n    assert_eq(read_sys_nonce(), 16);\n    assert_eq(rls_probe(), 1);\n    if pdf.len() > 20 { 0 } else { 1 }\n}\n#[test]\n#[capabilities(rng, sys)]\nfn test_adapter_cap_parity() {\n    assert_eq(read_sys_nonce(), 16);\n}\n",
    );
}

#[test]
fn test_v27_o502_capability_parity_check_oracle_test_and_build() {
    let dir = common::make_work_dir("v27_cap_parity");
    write_sample_saas_project(&dir);
    let (c1, out1, err1) = run_helo(&dir, &["check", "--json"]);
    assert_eq!(c1, 0, "check failed: {out1} {err1}");
    assert!(out1.contains("\"ok\": true") || out1.contains("\"ok\":true"), "{out1}");
    let (c2, out2, err2) = run_helo(&dir, &["oracle", "--json"]);
    assert_eq!(c2, 0, "oracle failed: {out2} {err2}");
    assert!(!out2.contains("O502"), "unexpected O502: {out2}");
    let (c3, out3, err3) = run_helo(&dir, &["test", "--all"]);
    assert_eq!(c3, 0, "test --all failed: {out3} {err3}");
    let bin = dir.join("app_bin");
    let (c4, out4, err4) = run_helo(&dir, &["build", "-o", bin.to_str().unwrap()]);
    assert_eq!(c4, 0, "build exe failed: {out4} {err4}");
    let run_out = common::exec_output_retry(&bin, &[]).expect("exec built bin");
    assert_eq!(run_out.status.code(), Some(0));
    let _ = std::fs::remove_dir_all(&dir);
}

fn read_pg_packet(s: &mut TcpStream) -> Option<(u8, Vec<u8>)> {
    let mut tag = [0u8; 1];
    s.read_exact(&mut tag).ok()?;
    let mut lb = [0u8; 4];
    s.read_exact(&mut lb).ok()?;
    let len = i32::from_be_bytes(lb) as usize;
    let mut body = vec![0u8; len.saturating_sub(4)];
    s.read_exact(&mut body).ok()?;
    Some((tag[0], body))
}

fn parse_bind_params(body: &[u8]) -> Vec<Option<String>> {
    let mut pos = 0;
    while pos < body.len() && body[pos] != 0 { pos += 1; }
    pos += 1;
    while pos < body.len() && body[pos] != 0 { pos += 1; }
    pos += 1;
    if pos + 2 > body.len() { return Vec::new(); }
    let fc = i16::from_be_bytes([body[pos], body[pos + 1]]) as usize;
    pos += 2 + fc * 2;
    if pos + 2 > body.len() { return Vec::new(); }
    let pc = i16::from_be_bytes([body[pos], body[pos + 1]]) as usize;
    pos += 2;
    let mut out = Vec::with_capacity(pc);
    for _ in 0..pc {
        if pos + 4 > body.len() { break; }
        let plen = i32::from_be_bytes([body[pos], body[pos + 1], body[pos + 2], body[pos + 3]]);
        pos += 4;
        if plen < 0 { out.push(None); } else {
            let n = plen as usize;
            out.push(Some(String::from_utf8_lossy(&body[pos..pos + n]).into_owned()));
            pos += n;
        }
    }
    out
}

type PgLog = Arc<Mutex<Vec<(String, Vec<Option<String>>)>>>;

fn serve_mock_pg(listener: TcpListener, log: PgLog) {
    let Ok((mut s, _)) = listener.accept() else { return; };
    let mut lb = [0u8; 4];
    if s.read_exact(&mut lb).is_err() { return; }
    let slen = i32::from_be_bytes(lb) as usize;
    let mut sb = vec![0u8; slen.saturating_sub(4)];
    if s.read_exact(&mut sb).is_err() { return; }
    if slen == 8 && sb == [4, 210, 22, 47] {
        let _ = s.write_all(b"N");
        if s.read_exact(&mut lb).is_err() { return; }
        let n2 = i32::from_be_bytes(lb) as usize;
        let mut b2 = vec![0u8; n2.saturating_sub(4)];
        if s.read_exact(&mut b2).is_err() { return; }
    }
    let _ = s.write_all(&[b'R', 0, 0, 0, 8, 0, 0, 0, 0, b'Z', 0, 0, 0, 5, b'I']);
    let mut cur_sql = String::new();
    while let Some((tag, body)) = read_pg_packet(&mut s) {
        if tag == b'P' && body.len() > 1 {
            let end = body[1..].iter().position(|&b| b == 0).unwrap_or(body.len() - 1);
            cur_sql = String::from_utf8_lossy(&body[1..1 + end]).into_owned();
        } else if tag == b'B' {
            log.lock().unwrap().push((cur_sql.clone(), parse_bind_params(&body)));
        } else if tag == b'S' {
            let mut msg = vec![b'C'];
            let c = b"SELECT 1\0";
            msg.extend_from_slice(&((4 + c.len()) as i32).to_be_bytes());
            msg.extend_from_slice(c);
            msg.extend_from_slice(&[b'Z', 0, 0, 0, 5, b'I']);
            let _ = s.write_all(&msg);
            if cur_sql == "COMMIT" { break; }
        } else if tag == b'X' { break; }
    }
}

#[test]
fn test_v27_pg_pool_rls_scoped_tx_and_bytea_null() {
    let _guard = common::JIT_ARGS_LOCK.lock().unwrap_or_else(|e| e.into_inner());
    let listener = TcpListener::bind("127.0.0.1:0").expect("bind pg mock");
    let port = listener.local_addr().unwrap().port();
    let log = Arc::new(Mutex::new(Vec::new()));
    let log_c = Arc::clone(&log);
    let jh = thread::spawn(move || serve_mock_pg(listener, log_c));
    let src = format!(
        "fn main() -> i64 {{\n    let pool = pg::pool_connect(\"postgres://ed:pw@127.0.0.1:{port}/app\", 1);\n    let rc = pg::with_rls_tx(pool, \"tenant-42\", \"actor-9\", |tx: i64| -> i64 {{\n        let raw = Bytes::from_str(\"AB\");\n        let mut ps = Vec::<str>::new();\n        ps.push(pg::bytes_param(&raw));\n        ps.push(pg::null_param());\n        pg::tx_exec(tx, \"INSERT INTO docs VALUES ($1, $2)\", &ps);\n        42\n    }});\n    assert_eq(rc, 42);\n    0\n}}\n"
    );
    let (_, code) = run_source_jit(&src, vec!["pg_rls_test.hl".into()]).expect("pg rls jit");
    assert_eq!(code, 0);
    let _ = jh.join();
    let entries = log.lock().unwrap();
    assert_eq!(entries[0].0, "BEGIN");
    assert_eq!(entries[1].0, "SELECT set_config('app.current_tenant_id', $1, true)");
    assert_eq!(entries[1].1, vec![Some("tenant-42".into())]);
    assert_eq!(entries[2].0, "SELECT set_config('app.current_actor_id', $1, true)");
    assert_eq!(entries[2].1, vec![Some("actor-9".into())]);
    assert_eq!(entries[3].0, "INSERT INTO docs VALUES ($1, $2)");
    assert_eq!(entries[3].1, vec![Some("\\x4142".into()), None]);
    assert_eq!(entries[4].0, "COMMIT");
}

#[test]
fn test_v27_concurrent_http_keepalive_router_and_binary_stream() {
    let _guard = common::JIT_ARGS_LOCK.lock().unwrap_or_else(|e| e.into_inner());
    let tmp = TcpListener::bind("127.0.0.1:0").unwrap();
    let port = tmp.local_addr().unwrap().port();
    drop(tmp);
    let src = format!(
        "fn main() -> i64 {{\n    let srv = Server::bind(\"127.0.0.1:{port}\");\n    let router = http::router_new();\n    http::router_add(router, \"POST\", \"/tenants/:slug/webhook\", 1);\n    http::router_add(router, \"GET\", \"/docs/pdf\", 2);\n    let mut req1 = srv.accept();\n    let rid = http::router_match(router, req1.method(), req1.path());\n    assert_eq(rid, 1);\n    assert_eq(http::router_param(router, \"slug\"), \"acme\");\n    assert_eq(req1.query(\"lang\"), \"de\");\n    assert_eq(req1.header(\"stripe-signature\"), \"t=1,v1=abc\");\n    assert_eq(req1.body_bytes().len(), 9);\n    req1.set_header(\"Access-Control-Allow-Origin\", \"*\");\n    req1.respond_json(200, \"{{\\\"ok\\\":true}}\");\n    let req2 = srv.accept();\n    let pdf = doc::pdf_render_text(\"Convention\", \"Art 1\");\n    req2.respond_bytes_with_headers(200, \"application/pdf\", \"Content-Disposition: attachment; filename=\\\"doc.pdf\\\"\", pdf);\n    srv.close();\n    0\n}}\n"
    );
    let jh = thread::spawn(move || {
        thread::sleep(std::time::Duration::from_millis(80));
        let mut c = TcpStream::connect(format!("127.0.0.1:{port}")).unwrap();
        let req1 = "POST /tenants/acme/webhook?lang=de HTTP/1.1\r\nHost: localhost\r\nStripe-Signature: t=1,v1=abc\r\nContent-Length: 9\r\nConnection: keep-alive\r\n\r\nraw-bytes";
        c.write_all(req1.as_bytes()).unwrap();
        let mut buf = [0u8; 1024];
        let n1 = c.read(&mut buf).unwrap();
        let s1 = String::from_utf8_lossy(&buf[..n1]);
        assert!(s1.contains("Access-Control-Allow-Origin: *") && s1.contains("{\"ok\":true}"), "{s1}");
        let mut c2 = TcpStream::connect(format!("127.0.0.1:{port}")).unwrap();
        c2.write_all(b"GET /docs/pdf HTTP/1.1\r\nHost: localhost\r\nConnection: close\r\n\r\n").unwrap();
        let mut raw2 = Vec::new();
        c2.read_to_end(&mut raw2).unwrap();
        let s2 = String::from_utf8_lossy(&raw2);
        assert!(s2.contains("Content-Disposition: attachment; filename=\"doc.pdf\"") && s2.contains("%PDF-1.4"), "{s2}");
    });
    let (_, code) = run_source_jit(&src, vec!["http_v27.hl".into()]).expect("http v27 jit");
    assert_eq!(code, 0);
    jh.join().unwrap();
}
