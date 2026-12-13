// SPDX-License-Identifier: Apache-2.0

mod common;

use helonium::run_source_jit;

#[test]
fn test_v13_http_router_matching() {
    let _guard = common::JIT_ARGS_LOCK.lock().unwrap_or_else(|e| e.into_inner());
    let src = r#"
fn main() -> i64 {
    let r = http::router_new();
    assert_eq(http::router_add(r, "GET", "/api/v1/users", 101), true);
    assert_eq(http::router_add(r, "GET", "/api/v1/users/:id", 102), true);
    assert_eq(http::router_add(r, "POST", "/api/v1/orgs/:org/users/:id", 103), true);
    assert_eq(http::router_add(r, "GET", "/static/*path", 104), true);

    assert_eq(http::router_match(r, "GET", "/api/v1/users"), 101);
    assert_eq(http::router_match(r, "GET", "/api/v1/users/42"), 102);
    assert_eq(http::router_param(r, "id"), "42");

    assert_eq(http::router_match(r, "POST", "/api/v1/orgs/codernic/users/99"), 103);
    assert_eq(http::router_param(r, "org"), "codernic");
    assert_eq(http::router_param(r, "id"), "99");

    assert_eq(http::router_match(r, "GET", "/static/css/app.min.css"), 104);
    assert_eq(http::router_param(r, "path"), "css/app.min.css");

    assert_eq(http::router_match(r, "POST", "/api/v1/users"), -1);
    assert_eq(http::router_match(r, "DELETE", "/api/v1/users/42"), -1);
    assert_eq(http::router_match(r, "GET", "/unknown/route"), -1);
    0
}
"#;
    let res = run_source_jit(src, vec!["router_test.hl".to_string()]);
    match res {
        Ok((_, c)) => assert_eq!(c, 0),
        Err(e) => panic!("failed: {:?}", e),
    }
}

#[test]
fn test_v13_http_request_full_loopback() {
    let _guard = common::JIT_ARGS_LOCK.lock().unwrap_or_else(|e| e.into_inner());
    let src = r#"
fn client_worker(url: str) -> i64 {
    async::sleep_ms(10);
    let hdrs = "{\"X-Custom\":\"Phase3\",\"Authorization\":\"Bearer token123\"}";
    let body = "{\"item\":\"server-rack\",\"qty\":4}";
    let resp = http::request("PUT", url + "/inventory/42", hdrs, body, 5000);
    assert_eq(resp.status(), 201);
    assert_eq(resp.body(), "{\"status\":\"accepted\",\"item_id\":42}");
    0
}

fn main() -> i64 {
    let host = "127.0.0.1:19871";
    let srv = Server::bind(host);
    let url = "http://" + host;
    let cli = spawn(client_worker(url));
    let req = srv.accept();
    assert_eq(req.method(), "PUT");
    assert_eq(req.path(), "/inventory/42");
    assert_eq(req.header("x-custom"), "Phase3");
    assert_eq(req.header("authorization"), "Bearer token123");
    assert_eq(req.body(), "{\"item\":\"server-rack\",\"qty\":4}");
    req.respond_json(201, "{\"status\":\"accepted\",\"item_id\":42}");
    assert_eq(cli.await(), 0);
    srv.close();
    0
}
"#;
    let res = run_source_jit(src, vec!["http_request_test.hl".to_string()]);
    match res {
        Ok((_, c)) => assert_eq!(c, 0),
        Err(e) => panic!("failed: {:?}", e),
    }
}

#[test]
fn test_v13_ws_accept_key_and_frame_codec() {
    let _guard = common::JIT_ARGS_LOCK.lock().unwrap_or_else(|e| e.into_inner());
    let src = r#"
fn main() -> i64 {
    let accept = ws::accept_key("dGhlIHNhbXBsZSBub25jZQ==");
    assert_eq(accept, "s3pPLMBiTxaQ9kYGzzhZRbK+xOo=");

    let msg1 = "Helonium RFC6455 WebSockets";
    let f1_masked = ws::frame_encode_text(msg1, true);
    assert_eq(ws::frame_decode_text(&f1_masked), msg1);

    let f1_unmasked = ws::frame_encode_text(msg1, false);
    assert_eq(ws::frame_decode_text(&f1_unmasked), msg1);

    let mut big_msg = "0123456789abcdef0123456789abcdef0123456789abcdef0123456789abcdef";
    big_msg = big_msg + big_msg + big_msg + "12345678";
    let f2_masked = ws::frame_encode_text(big_msg, true);
    assert_eq(ws::frame_decode_text(&f2_masked), big_msg);

    let f2_unmasked = ws::frame_encode_text(big_msg, false);
    assert_eq(ws::frame_decode_text(&f2_unmasked), big_msg);
    0
}
"#;
    let res = run_source_jit(src, vec!["ws_codec_test.hl".to_string()]);
    match res {
        Ok((_, c)) => assert_eq!(c, 0),
        Err(e) => panic!("failed: {:?}", e),
    }
}

#[test]
fn test_v13_ws_session_lifecycle() {
    let _guard = common::JIT_ARGS_LOCK.lock().unwrap_or_else(|e| e.into_inner());
    let src = r#"
fn main() -> i64 {
    let ws_proto = "ws://";
    let conn = ws::connect(ws_proto + "127.0.0.1:8080/events");
    assert_eq(conn >= 0, true);

    assert_eq(ws::send(conn, "msg-alpha"), true);
    assert_eq(ws::send(conn, "msg-beta"), true);

    let m1 = ws::recv(conn);
    assert_eq(m1, "msg-alpha");

    let m2 = ws::recv(conn);
    assert_eq(m2, "msg-beta");

    let m3 = ws::recv(conn);
    assert_eq(m3, "");

    assert_eq(ws::close(conn), true);
    assert_eq(ws::send(conn, "msg-gamma"), false);
    assert_eq(ws::recv(conn), "");
    0
}
"#;
    let res = run_source_jit(src, vec!["ws_session_test.hl".to_string()]);
    match res {
        Ok((_, c)) => assert_eq!(c, 0),
        Err(e) => panic!("failed: {:?}", e),
    }
}
