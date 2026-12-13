// SPDX-License-Identifier: Apache-2.0

mod common;

use helonium::{check_source, run_source_jit};

#[test]
fn v06_polymorphic_vec_operations() {
    let src = r#"
#[derive(Copy)]
struct Point { x: i64, y: i64 }
fn main() -> i64 {
    let mut pts = Vec::<Point>::new();
    assert_eq(pts.is_empty(), true);
    pts.push(Point { x: 10, y: 20 });
    pts.push(Point { x: 30, y: 40 });
    assert_eq(pts.len(), 2);
    assert_eq(pts.is_empty(), false);
    let p0 = pts.get(0);
    assert_eq(p0.x, 10);
    pts.set(0, Point { x: 100, y: 200 });
    let p0_new = pts.get(0);
    assert_eq(p0_new.x, 100);
    let popped = pts.pop_opt();
    assert_eq(popped.is_some(), true);
    assert_eq(popped.unwrap_or(Point { x: 0, y: 0 }).x, 30);
    assert_eq(pts.len(), 1);
    let rem = pts.remove(0);
    assert_eq(rem.x, 100);
    assert_eq(pts.is_empty(), true);
    0
}
"#;
    let _guard = common::JIT_ARGS_LOCK.lock().unwrap_or_else(|e| e.into_inner());
    let (_, code) = run_source_jit(src, vec![]).expect("vec jit failed");
    assert_eq!(code, 0);
}

#[test]
fn v06_polymorphic_map_and_set() {
    let src = r#"
#[derive(Copy)]
struct Item { id: i64, cost: f64 }
fn main() -> i64 {
    let mut m = Map::<str, Item>::new();
    assert_eq(m.is_empty(), true);
    m.insert("apple", Item { id: 1, cost: 2.5 });
    assert_eq(m.contains_key("apple"), true);
    assert_eq(m.contains_key("pear"), false);
    assert_eq(m.len(), 1);
    let it_opt = m.get("apple");
    assert_eq(it_opt.is_some(), true);
    assert_eq(it_opt.unwrap_or(Item { id: 0, cost: 0.0 }).id, 1);
    let rem = m.remove("apple");
    assert_eq(rem.is_some(), true);
    assert_eq(m.is_empty(), true);
    let mut s = Set::<str>::new();
    assert_eq(s.insert("tok1"), true);
    assert_eq(s.insert("tok1"), false);
    assert_eq(s.contains("tok1"), true);
    assert_eq(s.len(), 1);
    assert_eq(s.remove("tok1"), true);
    assert_eq(s.contains("tok1"), false);
    0
}
"#;
    let _guard = common::JIT_ARGS_LOCK.lock().unwrap_or_else(|e| e.into_inner());
    let (_, code) = run_source_jit(src, vec![]).expect("map/set jit failed");
    assert_eq!(code, 0);
}

#[test]
fn v06_option_result_try_operator() {
    let src = r#"
struct Config { port: i64, host: str }
fn find_port(ok: bool) -> Option<i64> {
    if ok { Option::<i64>::Some(8080) } else { Option::<i64>::None }
}
fn load_config(ok: bool) -> Option<Config> {
    let p = find_port(ok)?;
    Option::<Config>::Some(Config { port: p, host: "localhost" })
}
fn parse_val(v: i64) -> Result<i64, str> {
    if v > 0 { Result::<i64, str>::Ok(v * 2) } else { Result::<i64, str>::Err("negative") }
}
fn compute(v: i64) -> Result<i64, str> {
    let res = parse_val(v)?;
    Result::<i64, str>::Ok(res + 1)
}
fn main() -> i64 {
    let cfg_some = load_config(true);
    assert_eq(cfg_some.is_some(), true);
    let c = cfg_some.unwrap_or(Config { port: 0, host: "" });
    assert_eq(c.port, 8080);
    assert_eq(load_config(false).is_none(), true);
    let r_ok = compute(5);
    assert_eq(r_ok.is_ok(), true);
    assert_eq(r_ok.unwrap_or(0), 11);
    let r_err = compute(-1);
    assert_eq(r_err.is_err(), true);
    0
}
"#;
    let _guard = common::JIT_ARGS_LOCK.lock().unwrap_or_else(|e| e.into_inner());
    let (_, code) = run_source_jit(src, vec![]).expect("option/result try jit failed");
    assert_eq!(code, 0);
}

#[test]
fn v06_negative_borrow_move_and_try_checks() {
    let fail_move = r#"
struct Heavy { name: str }
fn main() {
    let mut v = Vec::<Heavy>::new();
    let h = Heavy { name: "test" };
    v.push(h);
    let _again = h.name;
}
"#;
    let diags = check_source(fail_move).err().expect("expected E0382");
    assert!(diags.iter().any(|d| d.code == "E0382"), "missing E0382");

    let fail_try = r#"
fn fail_fn() -> i64 {
    let opt = Option::<i64>::Some(42);
    let _val = opt?;
    0
}
"#;
    let diags2 = check_source(fail_try).err().expect("expected E0277");
    assert!(diags2.iter().any(|d| d.code == "E0277"), "missing E0277");
}

fn test_compile_pure_pipeline(dir: &std::path::Path) {
    let p = |s: &str| dir.join(s);
    let _ = std::fs::create_dir_all(p("src"));
    let _ = std::fs::write(p("codernic-manifest.json"), r#"{"schema":"https://codernic.dev/schemas/manifest-v2.json","name":"pure","version":"0.6.0","package_type":"application"}"#);
    let _ = std::fs::write(p("src/main.hl"), "fn step(x: i64) -> Result<i64, i64> { if x > 0 { Result::<i64, i64>::Ok(x * 2) } else { Result::<i64, i64>::Err(0) } }\nfn run() -> Result<i64, i64> { let v = step(21)?; Result::<i64, i64>::Ok(v) }\nfn main() { let _ = run(); }\n");
    let (art, _, _) = helonium::compile_project(dir, helonium::codegen::Target::host()).expect("compile pure failed");
    assert!(!art.ir.uses_rt);
    assert!(art.timings.tree_shake.active_subsystems().is_empty());
}

#[test]
fn v06_channel_task_and_pure_try_standalone_binary() {
    let _guard = common::JIT_ARGS_LOCK.lock().unwrap_or_else(|e| e.into_inner());
    let src = r#"
struct Point { x: i64, y: i64 }
fn worker(ch: Channel<Point>) -> Point {
    let p = ch.recv();
    Point { x: p.x * 2, y: p.y * 2 }
}
fn main() -> i64 {
    let ch = Channel::<Point>::new();
    let bg = spawn(worker(ch));
    ch.send(Point { x: 21, y: 42 });
    let res = bg.await();
    assert_eq(res.x, 42); assert_eq(res.y, 84);
    0
}
"#;
    let (_, code) = run_source_jit(src, vec![]).expect("channel task jit failed");
    assert_eq!(code, 0);

    let dir = std::env::temp_dir().join(format!("v06_pure_try_{}", std::process::id()));
    test_compile_pure_pipeline(&dir);
    let _ = std::fs::remove_dir_all(&dir);
}
