# HTTP and WebSocket Reference

Helonium features high-performance, asynchronous networking primitives built directly into the language runtime. Network operations require the explicit capability grant `#[capabilities("net")]`. URL routing and WebSocket protocol framing are isolated as zero-capability pure primitives.

## Capability Requirements

| Subsystem | Functions / Types | Required Capability |
| :--- | :--- | :--- |
| **HTTP Client & Pool** | `http::get`, `http::post_json`, `http::request`, `http::pool_stats` | `CAP_NET` ("net") |
| **HTTP Routing**| `router_new`, `router_add`, `router_match`, `router_param` | Pure (0 Caps) |
| **HTTP / TLS Server & SSE** | `Server::bind`, `Server::bind_tls`, `SseSink::*` | `CAP_NET` ("net") |
| **WS Handshake & Framing** | `ws::accept_key`, `frame_encode_text`, `frame_decode_text` | Pure (0 Caps) |
| **WS Channels** | `ws::connect`, `ws::send`, `ws::recv`, `ws::close` | `CAP_NET` ("net") |

---

## HTTP Client API

The `http` module provides client request primitives returning an `HttpResponse` handle.

### Verified Signatures

```hl
http::get(url: str) -> HttpResponse
http::post_json(url: str, body: str) -> HttpResponse
http::request(method: str, url: str, headers_json: str, body: str, timeout_ms: i64) -> HttpResponse
http::pool_stats() -> i64

// HttpResponse Methods
response.status() -> i64
response.body() -> str
response.body_bytes() -> Bytes
response.header(name: str) -> str
response.headers_json() -> Json
```

### Client Request Examples

```hl
#[capabilities("net")]
fn query_remote_service() -> Result<str, str> {
    // 1. Simple GET request
    let get_res: HttpResponse = http::get("https://api.internal/v1/health");
    if get_res.status() != 200 {
        return Err("Health check failed");
    }

    // 2. JSON POST request
    let payload: str = "{\"action\": \"ping\", \"version\": 1}";
    let post_res: HttpResponse = http::post_json("https://api.internal/v1/events", payload);
    if post_res.status() != 201 {
        return Err("Event emission rejected");
    }

    // 3. Custom HTTP request with structured headers and timeout
    let mut headers: Json = json::object();
    headers.set_str("Authorization", "Bearer secret_token");
    headers.set_str("Accept", "application/json");

    let req_res: HttpResponse = http::request(
        "PUT",
        "https://api.internal/v1/resource/10",
        headers.stringify(),
        "{\"status\": \"active\"}",
        5000
    );

    Ok(req_res.body())
}
```

---

## Pure URL Router

The URL router runs purely in memory without network authority. It compiles path patterns with wildcard or parameter bindings.

### Verified Signatures

```hl
http::router_new() -> i64
http::router_add(router: i64, method: str, pattern: str, handler_id: i64) -> bool
http::router_match(router: i64, method: str, path: str) -> i64
http::router_param(match_id: i64, name: str) -> str
```

### Router Example

```hl
fn setup_gateway_router() -> i64 {
    let r: i64 = http::router_new();
    http::router_add(r, "GET", "/api/v1/users/:user_id", 101);
    http::router_add(r, "POST", "/api/v1/users", 102);
    http::router_add(r, "DELETE", "/api/v1/users/:user_id", 103);
    r
}

fn dispatch_incoming_path(router: i64, method: str, path: str) -> Result<str, str> {
    let match_id: i64 = http::router_match(router, method, path);
    if match_id <= 0 {
        return Err("Route not found");
    }

    if match_id == 101 {
        let user_id: str = http::router_param(match_id, "user_id");
        return Ok("Handle GET for user: " + user_id);
    }

    Ok("Handled route: " + match_id.to_str())
}
```

---

## Native HTTP Server Listener & Worker Pool

The `Server` type manages socket listening, single-request polling, and multi-threaded worker pools with HTTP/1.1 persistent connections (`keep-alive`).

### Verified Signatures

```hl
Server::bind(addr: str) -> Server
Server::bind_tls(addr: str, cert_pem: str, key_pem: str) -> Server

// Server Lifecycle & Accept
server.local_addr() -> str
server.clone() -> Server
server.is_closed() -> bool
server.close()
server.shutdown()
server.accept() -> Request
server.try_accept() -> Option<Request>
server.accept_timeout_ms(ms: i64) -> Option<Request>

// Multi-Threaded Worker Pool (Send closure + epoll idle reactor)
server.serve_workers(workers: i64, handler: Fn(Request))
server.accept_pooled(workers: i64, handler: Fn(Request))
server.serve(handler: Fn(Request))

// Request Inspection & Responses
req.method() -> str
req.path() -> str
req.body() -> str
req.body_bytes() -> Bytes
req.headers_json() -> Json
req.query_json() -> Json
req.remote_addr() -> str
req.query(key: str) -> str
req.header(name: str) -> str
req.set_header(name: str, value: str)
req.respond_text(status: i64, body: str)
req.respond_json(status: i64, body: str)
req.respond_with(status: i64, content_type: str, body: str)
req.respond_bytes(status: i64, content_type: str, body: Bytes)
req.respond_with_headers(status: i64, content_type: str, headers_json: str, body: str)
req.respond_bytes_with_headers(status: i64, content_type: str, headers_json: str, body: Bytes)

// Server-Sent Events (SSE) & WebSocket Upgrade
req.start_sse() -> SseSink
req.upgrade_ws() -> i64
sink.send(event: str, data: str) -> bool
sink.pipe_post(url: str, headers_json: str, body: str, timeout_ms: i64) -> str
sink.is_open() -> bool
sink.close() -> bool
```

### HTTP/1.1 Keep-Alive, `epoll` Reactor & TLS

- **`serve_workers(workers, handler)`** / **`accept_pooled(workers, handler)`** spawn `workers` OS worker threads (`1..=256`) backed by an `epoll` idle-connection reactor on Linux, `TCP_NODELAY`, and frame coalescing.
- **HTTP/1.1 Keep-Alive & Outbound Pooling**: Pooled server and client connections reuse TCP sockets cleanly and expose `http::pool_stats()`.
- **Native TLS (`Server::bind_tls`) & Streaming (`SseSink`, `upgrade_ws`)**: Serve HTTPS directly from PEM cert/key pairs, stream chunked SSE frames with `req.start_sse()`, or proxy upstream SSE POST streams with `sink.pipe_post(...)`.
- **Graceful Shutdown**: Calling `server.close()` or `server.shutdown()` stops the accept loop, wakes pooled workers, and joins active worker threads before returning.

### Server Example

```hl
struct HitCount { n: i64 }

#[capabilities("net", "stdio")]
fn run_server_listener() {
    let srv: Server = Server::bind("127.0.0.1:8080");
    let stop_srv: Server = srv.clone();
    let hits = Shared::new(HitCount { n: 0 });
    let h_srv = hits.clone();

    srv.serve_workers(4, move |req: Request| {
        if req.path() == "/stop" {
            req.respond_text(200, "bye");
            stop_srv.close();
            return;
        }
        let n = h_srv.with(|st: &mut HitCount| -> i64 { st.n = st.n + 1; st.n });
        req.respond_json(200, "{\"hit\":" + n.to_str() + "}");
    });
}
```

---

## WebSocket Client and Protocol Engine (`ws`)

The `ws` module provides pure RFC 6455 frame codecs and network channels.

### Verified Signatures

```hl
// Pure Handshake and Framing
ws::accept_key(client_key: str) -> str
ws::frame_encode_text(msg: str, masked: bool) -> Bytes
ws::frame_decode_text(frame: &Bytes) -> str

// Network Operations (Requires CAP_NET)
ws::connect(url: str) -> i64
ws::send(ch: i64, msg: str) -> bool
ws::recv(ch: i64) -> str
ws::close(ch: i64) -> bool
```

### WebSocket Streaming Client

```hl
#[capabilities("net")]
fn consume_market_feed(endpoint: str) -> Result<i64, str> {
    let ch: i64 = ws::connect(endpoint);
    if ch <= 0 {
        return Err("WebSocket connection failed");
    }

    // Subscribe to feed
    let ok: bool = ws::send(ch, "{\"op\": \"subscribe\", \"topic\": \"trades\"}");
    if !ok {
        ws::close(ch);
        return Err("Failed to send subscription");
    }

    // Read payload frame
    let payload: str = ws::recv(ch);
    let ok_close: bool = ws::close(ch);

    Ok(payload.len())
}
```
