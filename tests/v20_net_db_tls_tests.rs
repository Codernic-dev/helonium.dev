// SPDX-License-Identifier: Apache-2.0

use std::io::{Read, Write};
use std::net::TcpListener;
use std::thread;

use helonium::rt::db::pg_scram::{
    b64_encode, hmac_sha256, pbkdf2_hmac_sha256, scram_client_final, scram_client_first,
    scram_verify_server_final, sha256,
};
use helonium::rt::db::pg_tcp::PgTcpConn;
use helonium::rt::db::types::Cell;
use helonium::rt::http::client::send_http_request;
use helonium::rt::http::tls_sys::probe_tls_available;
use helonium::run_source_jit;

#[test]
fn wave5_tls_libssl_probe_and_http_chunked_decoding() {
    assert!(probe_tls_available(), "libssl shared library should load cleanly on host");
    let srv = TcpListener::bind("127.0.0.1:0").expect("bind http chunked");
    let addr = srv.local_addr().unwrap();
    let t = thread::spawn(move || {
        if let Ok((mut s, _)) = srv.accept() {
            let mut req_buf = [0u8; 512];
            let _ = s.read(&mut req_buf);
            let resp = "HTTP/1.1 200 OK\r\nTransfer-Encoding: chunked\r\nConnection: close\r\n\r\n5\r\nhello\r\n6\r\n world\r\n0\r\n\r\n";
            let _ = s.write_all(resp.as_bytes());
        }
    });
    let (status, body) = send_http_request("GET", &format!("http://{addr}/ping"), None);
    let _ = t.join();
    assert_eq!(status, 200);
    assert_eq!(body, "hello world");
}

#[test]
fn wave5_pg_scram_sha256_crypto_and_wire_v3_server_roundtrip() {
    assert_eq!(format!("{:02x}{:02x}", sha256(b"abc")[0], sha256(b"abc")[1]), "ba78");
    let (c_first, bare) = scram_client_first("alice", "rOprNGfwEbeRWgbNEkqO");
    assert_eq!(c_first, "n,,n=alice,r=rOprNGfwEbeRWgbNEkqO");
    let srv_first = "r=rOprNGfwEbeRWgbNEkqO%hvYDpWUa2RaTCAfuxFIlj,s=c2FsdDEyMzQ=,i=4096";
    let (c_final, srv_sig) = scram_client_final("pencil", &bare, srv_first).expect("scram final");
    let salted = pbkdf2_hmac_sha256(b"pencil", b"salt1234", 4096);
    let auth_msg = format!("{bare},{srv_first},c=biws,r=rOprNGfwEbeRWgbNEkqO%hvYDpWUa2RaTCAfuxFIlj");
    let expected_v = format!("v={}", b64_encode(&hmac_sha256(&hmac_sha256(&salted, b"Server Key"), auth_msg.as_bytes())));
    assert!(c_final.starts_with("c=biws,r=rOprNGfwEbeRWgbNEkqO%hvYDpWUa2RaTCAfuxFIlj,p="));
    assert!(scram_verify_server_final(&expected_v, &srv_sig));

    let srv = TcpListener::bind("127.0.0.1:0").expect("bind pg");
    let addr = srv.local_addr().unwrap();
    let t = thread::spawn(move || {
        if let Ok((mut s, _)) = srv.accept() {
            let mut buf = [0u8; 512];
            let _ = s.read(&mut buf);
            let mut sasl = vec![b'R', 0, 0, 0, 23, 0, 0, 0, 10];
            sasl.extend_from_slice(b"SCRAM-SHA-256\0\0");
            let _ = s.write_all(&sasl);
            let n = s.read(&mut buf).unwrap_or(0);
            let bare_r = String::from_utf8_lossy(&buf[23..n]).trim_start_matches("n,,").to_string();
            let sf = "r=helo20noncesrv99,s=c2FsdDEyMzQ=,i=4096";
            let mut cont = vec![b'R', 0, 0, 0, (8 + sf.len()) as u32 as u8, 0, 0, 0, 11];
            cont.extend_from_slice(sf.as_bytes());
            let _ = s.write_all(&cont);
            let _ = s.read(&mut buf);
            let s2 = pbkdf2_hmac_sha256(b"pw", b"salt1234", 4096);
            let amsg = format!("{bare_r},{sf},c=biws,r=helo20noncesrv99");
            let sv = format!("v={}", b64_encode(&hmac_sha256(&hmac_sha256(&s2, b"Server Key"), amsg.as_bytes())));
            let mut fin = vec![b'R', 0, 0, 0, (8 + sv.len()) as u32 as u8, 0, 0, 0, 12];
            fin.extend_from_slice(sv.as_bytes());
            fin.extend_from_slice(&[b'R', 0, 0, 0, 8, 0, 0, 0, 0, b'Z', 0, 0, 0, 5, b'I']);
            let _ = s.write_all(&fin);
            let _ = s.read(&mut buf);
            let _ = s.set_read_timeout(Some(std::time::Duration::from_millis(50)));
            let mut reply = vec![b'T', 0, 0, 0, 28, 0, 1];
            reply.extend_from_slice(b"val\0");
            reply.extend_from_slice(&[0; 6]);
            reply.extend_from_slice(&23u32.to_be_bytes());
            reply.extend_from_slice(&[0; 8]);
            reply.extend_from_slice(&[b'D', 0, 0, 0, 12, 0, 1, 0, 0, 0, 2, b'4', b'2']);
            reply.extend_from_slice(&[b'C', 0, 0, 0, 13, b'S', b'E', b'L', b'E', b'C', b'T', b' ', b'1', 0]);
            reply.extend_from_slice(&[b'Z', 0, 0, 0, 5, b'I']);
            let _ = s.write_all(&reply);
            let _ = s.read(&mut buf);
        }
    });
    let mut conn = PgTcpConn::connect(&format!("postgres://helo:pw@{addr}/app?sslmode=disable")).expect("pg connect");
    let (_, qrows) = conn.exec_extended("SELECT 42", &[]).expect("pg query");
    let _ = t.join();
    assert_eq!(qrows.columns, vec!["val".to_string()]);
    assert_eq!(qrows.rows[0][0], Cell::Int(42));
}

#[test]
fn wave5_redis_pooled_resp_and_no_silent_fallback() {
    let srv = TcpListener::bind("127.0.0.1:0").expect("bind redis");
    let addr = srv.local_addr().unwrap();
    let t = thread::spawn(move || {
        if let Ok((mut s, _)) = srv.accept() {
            let mut buf = [0u8; 256];
            let _ = s.read(&mut buf);
            let _ = s.write_all(b"+OK\r\n");
            let _ = s.read(&mut buf);
            let _ = s.write_all(b"$3\r\nbar\r\n");
        }
    });
    let src = format!(
        "fn main() -> i64 {{\n    let bad = redis::connect(\"redis://127.0.0.1:1\");\n    assert_eq(bad < 0, true);\n    let h = redis::connect(\"redis://{addr}\");\n    assert_eq(h >= 0, true);\n    assert_eq(redis::set(h, \"foo\", \"bar\"), true);\n    assert_eq(redis::get(h, \"foo\"), \"bar\");\n    0\n}}\n"
    );
    let (_, code) = run_source_jit(&src, vec![]).expect("redis jit");
    let _ = t.join();
    assert_eq!(code, 0);
}
