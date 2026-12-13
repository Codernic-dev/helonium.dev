// SPDX-License-Identifier: Apache-2.0

use std::fs;
use std::path::PathBuf;
use std::sync::Mutex;
use helonium::run_project_jit;

static TEST_LOCK: Mutex<()> = Mutex::new(());

fn temp_dir(name: &str) -> PathBuf {
    let p = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("target/helo_test_tmp")
        .join(format!("{}_{}", name, std::process::id()));
    let _ = fs::create_dir_all(&p);
    p
}

fn run_hl(name: &str, src: &str) -> i32 {
    let dir = temp_dir(name);
    let _ = fs::create_dir_all(dir.join("src"));
    let _ = fs::write(
        dir.join("codernic-manifest.json"),
        r#"{"name":"raii_test","version":"1.0.0","package_type":"application"}"#,
    );
    let _ = fs::write(dir.join("src/main.hl"), src);
    let (_t, code) = run_project_jit(&dir, Vec::new()).expect("JIT failed");
    let _ = fs::remove_dir_all(&dir);
    code
}

#[test]
fn v22_struct_field_raii_loop_and_field_move_safety() {
    let _guard = TEST_LOCK.lock().unwrap_or_else(|e| e.into_inner());
    let src = r#"
struct Bag { v: Vec<f64>, b: Bytes, t: Tensor }
fn make_bag(k: i64) -> Bag {
    let mut v = Vec::<f64>::new();
    v.push(k.to_f64());
    let mut b = Bytes::new();
    b.push(65);
    let t = deming::zeros(2, 2);
    Bag { v, b, t }
}
fn take_moved_field() -> Vec<f64> {
    let bag = make_bag(42);
    let v = bag.v;
    v
}
fn main() -> i64 {
    let mut i: i64 = 0;
    let mut acc: i64 = 0;
    while i < 200 {
        let bag = make_bag(i);
        acc = acc + bag.b.len() + bag.v.len();
        i = i + 1;
    }
    let moved = take_moved_field();
    if acc == 400 && moved.len() == 1 && moved.get(0) == 42.0 { 0 } else { 1 }
}
"#;
    assert_eq!(run_hl("struct_loop", src), 0);
}

#[test]
fn v22_loop_reassignment_drops_previous_handles() {
    let _guard = TEST_LOCK.lock().unwrap_or_else(|e| e.into_inner());
    let src = r#"
fn make_vec(v: i64) -> Vec<i64> {
    let mut out = Vec::<i64>::new();
    out.push(v);
    out
}
fn main() -> i64 {
    let mut cur = make_vec(0);
    let mut i: i64 = 1;
    while i <= 500 {
        cur = make_vec(cur.get(0) + 1);
        i = i + 1;
    }
    if cur.get(0) == 500 { 0 } else { 1 }
}
"#;
    assert_eq!(run_hl("assign_drop", src), 0);
}

#[test]
fn v24_copy_field_read_and_rvalue_temp_drops_prevent_leaks() {
    let _guard = TEST_LOCK.lock().unwrap_or_else(|e| e.into_inner());
    let before = helonium::sys_limits::read_process_rss_bytes();
    let src = r#"
struct Pair { loss: f64, buf: Vec<f64> }
fn make_pair(n: i64) -> Pair {
    let buf = simd::zeros_f64(n);
    Pair { loss: 1.5, buf }
}
fn main() -> i64 {
    let mut i: i64 = 0;
    let mut acc = 0.0;
    let mut w = deming::zeros(128, 128);
    let mut row = simd::zeros_f64(128 * 128);
    while i < 400 {
        let p = make_pair(8192);
        acc = acc + p.loss;
        acc = acc + make_pair(8192).loss;
        let prod = deming::from_vec(&row, 128, 128).matmul(&w);
        acc = acc + prod.get(0, 0);
        let _ = &w;
        i = i + 1;
    }
    if acc > 0.0 { 0 } else { 1 }
}
"#;
    assert_eq!(run_hl("rvalue_copy_field_drop", src), 0);
    let after = helonium::sys_limits::read_process_rss_bytes();
    let delta_mb = after.saturating_sub(before) / (1024 * 1024);
    assert!(delta_mb < 64, "RSS grew by {} MB across 400 loop iterations", delta_mb);
}
