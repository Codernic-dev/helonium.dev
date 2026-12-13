// SPDX-License-Identifier: Apache-2.0

mod common;

use helonium::{check_source, run_source_jit};

fn jit_ok(src: &str) -> i32 {
    let _g = common::JIT_ARGS_LOCK.lock().unwrap_or_else(|e| e.into_inner());
    match run_source_jit(src, vec![]) {
        Ok((_, code)) => code,
        Err(diags) => panic!("expected clean JIT run, got diagnostics: {:?}", diags),
    }
}

#[test]
fn test_shared_mutex_rwlock_structs_across_threads() {
    let src = r#"
struct AppState { hits: i64, label: str }

fn main() -> i64 {
    let shared = Shared::new(AppState { hits: 0, label: "ok" });
    let mtx = Mutex::new(10);
    let rwl = RwLock::new(AppState { hits: 1, label: "init" });
    let t1 = {
        let s1 = shared.clone();
        let m1 = mtx.clone();
        let r1 = rwl.clone();
        spawn(move || -> i64 {
            s1.with(|st: &mut AppState| -> i64 { st.hits = st.hits + 5; st.hits });
            m1.fetch_add(7);
            r1.write(|rw: &mut AppState| { rw.hits = rw.hits + 10; });
            1
        })
    };
    let t2 = {
        let s2 = shared.clone();
        let m2 = mtx.clone();
        spawn(move || -> i64 {
            s2.with(|st: &mut AppState| -> i64 { st.hits = st.hits + 3; st.hits });
            m2.fetch_add(3);
            1
        })
    };
    let _ = t1.await();
    let _ = t2.await();
    let final_state = shared.get();
    let rw_hits = rwl.read(|rw: &AppState| -> i64 { rw.hits });
    let prev = mtx.swap(99);
    if final_state.hits == 8 && prev == 20 && mtx.get() == 99 && rw_hits == 11 { 0 } else { 1 }
}
"#;
    assert_eq!(jit_ok(src), 0);
}

#[test]
fn test_closures_higher_order_and_multi_slot_tasks() {
    let src = r#"
struct PairOut { sum: i64, tag: str }

fn apply_twice(f: Fn(i64) -> i64, x: i64) -> i64 {
    f(f(x))
}

fn main() -> i64 {
    let mut acc: i64 = 10;
    let inc = |d: i64| -> i64 { acc = acc + d; acc };
    let r1 = inc(5);
    let mul = |v: i64| -> i64 { v * 2 };
    let r2 = apply_twice(mul, 3);
    let cpus = async::num_cpus();
    let t = spawn(move || -> PairOut {
        async::yield_now();
        PairOut { sum: r1 + r2, tag: "done" }
    });
    let res = t.await();
    if cpus >= 1 && res.sum == 27 && res.tag == "done" { 0 } else { 1 }
}
"#;
    assert_eq!(jit_ok(src), 0);
}

#[test]
fn test_send_safety_rejects_non_send_captures() {
    let err_ref_closure = r#"
fn main() {
    let mut x: i64 = 1;
    let _t = spawn(|| { x = x + 1; });
}
"#;
    let diags1 = match check_source(err_ref_closure) {
        Err(d) => d,
        Ok(_) => panic!("stack-ref closure inside spawn must be rejected"),
    };
    assert!(diags1.iter().any(|d| d.code == "E0597"), "expected E0597, got {:?}", diags1);

    let err_ref_arg = r#"
fn worker(p: &mut i64) { *p = *p + 1; }
fn main() {
    let mut x: i64 = 1;
    let _t = spawn(worker(&mut x));
}
"#;
    let diags2 = match check_source(err_ref_arg) {
        Err(d) => d,
        Ok(_) => panic!("reference argument in spawn must be rejected"),
    };
    assert!(diags2.iter().any(|d| d.code == "E0597"), "expected E0597, got {:?}", diags2);
}

#[test]
fn test_http_server_serve_workers_and_graceful_close() {
    let src = r#"
struct Counter { ok: i64 }

fn main() -> i64 {
    let srv = Server::bind("127.0.0.1:0");
    let addr = srv.local_addr();
    let stats = Shared::new(Counter { ok: 0 });
    if srv.is_closed() { return 2; }
    if srv.try_accept().is_some() { return 3; }
    if srv.accept_timeout_ms(5).is_some() { return 4; }
    let srv2 = Server::bind("127.0.0.1:0");
    let addr2 = srv2.local_addr();
    let srv2_stop = srv2.clone();
    let st_srv = stats.clone();
    let worker_task = spawn(move || {
        srv2.serve_workers(4, move |req: Request| {
            let p = req.path();
            if p == "/stop" {
                req.respond_text(200, "stopping");
                srv2_stop.close();
                return;
            }
            let _n = st_srv.with(|c: &mut Counter| -> i64 { c.ok = c.ok + 1; c.ok });
            req.respond_json(200, "{\"ok\":true}");
        });
    });
    let r1 = http::get("http://" + addr2 + "/ping");
    let r2 = http::get("http://" + addr2 + "/ping");
    let r3 = http::get("http://" + addr2 + "/stop");
    let _ = worker_task.await();
    let final_ok = stats.get().ok;
    srv.close();
    if addr != "" && r1.status() == 200 && r2.status() == 200 && r3.status() == 200 && final_ok == 2 && srv.is_closed() {
        0
    } else { 1 }
}
"#;
    assert_eq!(jit_ok(src), 0);
}

#[test]
fn test_channel_bounded_timeouts_and_close() {
    let src = r#"
struct Msg { id: i64, body: str }

fn main() -> i64 {
    let ch: Channel<Msg> = Channel::bounded(2);
    if !ch.is_empty() || ch.is_closed() { return 2; }
    let ok1 = ch.try_send(Msg { id: 1, body: "a" });
    let ok2 = ch.try_send(Msg { id: 2, body: "b" });
    let ok3 = ch.try_send(Msg { id: 3, body: "c" });
    if !ok1 || !ok2 || ok3 || ch.len() != 2 { return 3; }
    let r1 = ch.try_recv();
    let r2 = ch.try_recv();
    let r_empty = ch.recv_timeout_ms(5);
    ch.close();
    let r_closed = ch.recv_opt();
    if r1.is_some() && r2.is_some() && r_empty.is_none() && ch.is_closed() && r_closed.is_none() {
        0
    } else { 1 }
}
"#;
    assert_eq!(jit_ok(src), 0);
}

#[test]
fn test_aot_native_concurrency_execution() {
    let src = r#"
struct BoxVal { v: i64 }

fn main() -> i64 {
    let state = Shared::new(BoxVal { v: 21 });
    let s1 = state.clone();
    let t = spawn(move || -> i64 {
        s1.with(|b: &mut BoxVal| -> i64 { b.v = b.v * 2; b.v })
    });
    let out = t.await();
    if out == 42 && state.get().v == 42 { 0 } else { 1 }
}
"#;
    let (code, _) = common::compile_and_run_host("v25_aot_concurrency", src);
    assert_eq!(code, 0);
}
