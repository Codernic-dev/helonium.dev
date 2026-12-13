// SPDX-License-Identifier: Apache-2.0

mod common;

use std::fs;
use helonium::{audit_project, check_source, check_source_with_opts, run_source_jit};

#[test]
fn v05_bytes_methods_and_cross_spawn_move() {
    let src = r#"
fn worker(b: Bytes) -> i64 { b.len() }
fn main() -> i64 {
    let b_empty = Bytes::new();
    assert_eq(b_empty.is_empty(), true);
    let mut b_cap = Bytes::with_capacity(16);
    b_cap.push(65);
    assert_eq(b_cap.len(), 1); assert_eq(b_cap.is_empty(), false);
    assert_eq(b_cap.get(0), 65); assert_eq(b_cap.get(10), -1);
    b_cap.set(0, 66); assert_eq(b_cap.get(0), 66);
    let b_str = Bytes::from_str("Hello"); assert_eq(b_str.to_utf8(), "Hello");
    let b_hex = Bytes::from_hex("0x48656c6c6f"); assert_eq(b_hex.to_hex(), "48656c6c6f");
    let mut combo = Bytes::new();
    combo.extend(&b_str); combo.extend(&b_hex);
    assert_eq(combo.len(), 10);
    let sl = combo.slice(0, 5); assert_eq(sl.to_utf8(), "Hello");
    let cl = sl.clone_buf(); assert_eq(cl.to_utf8(), "Hello");
    assert_eq(sl.blake3_hex().len(), 64);
    let bg = spawn(worker(cl));
    assert_eq(bg.await(), 5);
    0
}
"#;
    let _guard = common::JIT_ARGS_LOCK.lock().unwrap_or_else(|e| e.into_inner());
    let (_, code) = run_source_jit(src, vec![]).expect("bytes methods jit failed");
    assert_eq!(code, 0);
}

#[test]
fn v05_bytes_borrow_checker_move_semantics() {
    let fail_src = r#"
fn consume(b: Bytes) -> i64 { b.len() }
fn main() {
    let b = Bytes::from_str("move_me");
    let _x = consume(b);
    let _y = consume(b);
}
"#;
    let diags = check_source(fail_src).err().expect("expected borrow checker failure");
    assert!(diags.iter().any(|d| d.code == "E0382"), "missing E0382 use-after-move");

    let pass_src = r#"
fn inspect_bytes(b: &Bytes) -> i64 { b.len() }
fn append_byte(b: &mut Bytes, val: i64) { b.push(val); }
fn main() -> i64 {
    let mut b = Bytes::new();
    append_byte(&mut b, 42);
    let l = inspect_bytes(&b);
    assert_eq(l, 1);
    0
}
"#;
    let _guard = common::JIT_ARGS_LOCK.lock().unwrap_or_else(|e| e.into_inner());
    let (_, code) = run_source_jit(pass_src, vec![]).expect("bytes borrow pass failed");
    assert_eq!(code, 0);
}

#[test]
fn v05_bytes_binary_io_roundtrip_and_oracles() {
    let work = common::make_work_dir("bytes_io_oracles");
    let bin_path = work.join("payload.bin").to_str().unwrap_or("payload.bin").replace('\\', "/");
    let io_src = format!(r#"
fn main() -> i64 {{
    let mut b = Bytes::new();
    b.push(0); b.push(255); b.push(128); b.push(127);
    let ok = fs::write_bytes("{bin_path}", &b);
    assert_eq(ok, true);
    let r = fs::read_bytes("{bin_path}");
    assert_eq(r.len(), 4);
    assert_eq(r.get(0), 0); assert_eq(r.get(1), 255);
    assert_eq(r.get(2), 128); assert_eq(r.get(3), 127);
    assert_eq(r.to_hex(), "00ff807f");
    0
}}
"#);
    let _guard = common::JIT_ARGS_LOCK.lock().unwrap_or_else(|e| e.into_inner());
    let (_, code) = run_source_jit(&io_src, vec![]).expect("bytes io failed");
    assert_eq!(code, 0);

    let s_pure = "#[capabilities(pure)]\nfn main() { let _b = fs::read_bytes(\"x\"); }\n";
    let e_pure = check_source_with_opts(s_pure, &[], 0).err().unwrap_or_default();
    assert!(e_pure.iter().any(|d| d.code == "O502"), "missing O502");

    let unit_dir = work.join("unit_proj");
    let _ = fs::create_dir_all(unit_dir.join("src"));
    let _ = fs::create_dir_all(unit_dir.join("tests/unit"));
    let _ = fs::write(unit_dir.join("src/main.hl"), "fn main() { println(\"ok\"); }\n");
    let _ = fs::write(unit_dir.join("tests/unit/t.unit.hl"), "#[test]\nfn test_u() { let _b = fs::read_bytes(\"x\"); }\n");
    let unit_err = audit_project(&unit_dir).err().map(|e| e.render(false)).unwrap_or_default();
    assert!(unit_err.contains("O307"), "missing O307: {}", unit_err);
    let _ = fs::remove_dir_all(&work);
}
