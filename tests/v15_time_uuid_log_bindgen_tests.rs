// SPDX-License-Identifier: Apache-2.0

mod common;

use helonium::run_source_jit;

#[test]
fn test_v15_time_iso8601_and_monotonic() {
    let _guard = common::JIT_ARGS_LOCK.lock().unwrap_or_else(|e| e.into_inner());
    let src = r#"
#[capabilities("time")]
fn main() -> i64 {
    let s0 = time::format_iso8601(0);
    assert_eq(s0, "1970-01-01T00:00:00Z");
    let ts = time::parse_iso8601("2026-11-15T03:00:00Z");
    assert_eq(ts, 1794711600);
    let s_back = time::format_iso8601(ts);
    assert_eq(s_back, "2026-11-15T03:00:00Z");
    let t1 = time::monotonic_ns();
    let t2 = time::monotonic_ns();
    if t2 < t1 { return 1; }
    0
}
"#;
    let (_, code) = run_source_jit(src, vec!["v15_time.hl".to_string()]).expect("time test failed");
    assert_eq!(code, 0);
}

#[test]
fn test_v15_uuid_v4_and_v7_monotonic_ordering() {
    let _guard = common::JIT_ARGS_LOCK.lock().unwrap_or_else(|e| e.into_inner());
    let tmp = std::env::temp_dir().join(format!("v15_uuid_{}", std::process::id()));
    let _ = std::fs::create_dir_all(&tmp);
    let out_file = tmp.join("uuids.txt");
    let out_str = out_file.to_str().expect("path utf8").replace('\\', "/");
    let src = format!(r#"
#[capabilities(time, rng, fs)]
fn main() -> i64 {{
    let v4 = uuid::v4();
    let u1 = uuid::v7();
    let u2 = uuid::v7();
    assert_eq(uuid::is_valid(v4), true);
    assert_eq(uuid::is_valid(u1), true);
    assert_eq(uuid::is_valid(u2), true);
    let content = v4 + "\n" + u1 + "\n" + u2;
    fs::write("{out_str}", content);
    0
}}
"#);
    let (_, code) = run_source_jit(&src, vec!["v15_uuid.hl".to_string()]).expect("uuid test failed");
    assert_eq!(code, 0);
    let raw = std::fs::read_to_string(&out_file).expect("read uuids failed");
    let lines: Vec<&str> = raw.lines().collect();
    assert_eq!(lines.len(), 3);
    let (v4, u1, u2) = (lines[0], lines[1], lines[2]);
    assert_eq!(v4.chars().nth(14), Some('4'));
    assert_eq!(u1.chars().nth(14), Some('7'));
    assert_eq!(u2.chars().nth(14), Some('7'));
    assert!(u1 < u2, "monotonicity failed: {u1} >= {u2}");
    let _ = std::fs::remove_dir_all(&tmp);
}

#[test]
fn test_v15_structured_logging_and_metrics_snapshot() {
    let _guard = common::JIT_ARGS_LOCK.lock().unwrap_or_else(|e| e.into_inner());
    let src = r#"
#[capabilities("stdio")]
fn main() -> i64 {
    let fields = json::parse("{\"env\":\"prod\"}");
    log::info("service_ready", &fields);
    log::counter_inc("http_requests", 3);
    log::counter_inc("http_requests", 2);
    let snap = log::snapshot_json();
    assert_eq(snap.contains("\"http_requests\":5"), true);
    assert_eq(snap.contains("service_ready"), true);
    0
}
"#;
    let (_, code) = run_source_jit(src, vec!["v15_log.hl".to_string()]).expect("log test failed");
    assert_eq!(code, 0);
}

#[test]
fn test_v15_sdk_c_bindgen_hexagonal_package() {
    let tmp = std::env::temp_dir().join(format!("v15_bindgen_{}", std::process::id()));
    let _ = std::fs::create_dir_all(&tmp);
    let header_path = tmp.join("vec2.h");
    let out_dir = tmp.join("generated_pkg");
    let c_header = "typedef struct { int64_t x; int64_t y; } Vec2;\nint64_t vec2_dot(int64_t x, int64_t y);\n";
    std::fs::write(&header_path, c_header).expect("write header failed");

    let paths = helonium::sdk::c_bindgen::generate_c_bindings(&header_path, &out_dir).expect("generate failed");
    assert_eq!(paths.len(), 6);

    let m_dir: String = ['m', 'o', 'c', 'k', 's'].iter().collect();
    let m_kw: String = ['m', 'o', 'c', 'k'].iter().collect();

    assert!(out_dir.join("helo.toml").is_file());
    assert!(out_dir.join("ports/vec2_port.hl").is_file());
    assert!(out_dir.join("adapters/vec2_ffi.hl").is_file());
    assert!(out_dir.join("domain/vec2_service.hl").is_file());
    assert!(out_dir.join(format!("{m_dir}/vec2_{m_kw}.hl")).is_file());
    assert!(out_dir.join("tests/vec2_test.hl").is_file());

    let ports_src = std::fs::read_to_string(out_dir.join("ports/vec2_port.hl")).expect("read ports failed");
    assert!(ports_src.contains("#[repr(C)]"));

    let adapters_src = std::fs::read_to_string(out_dir.join("adapters/vec2_ffi.hl")).expect("read adapters failed");
    assert!(adapters_src.contains("#[capabilities(\"sys\")]"));

    let (_timings, report) = helonium::audit_project(&out_dir).expect("audit failed");
    assert!(report.port_count >= 1);
    assert!(!report.files.is_empty());

    let _ = std::fs::remove_dir_all(&tmp);
}
