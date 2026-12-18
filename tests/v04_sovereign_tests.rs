// SPDX-License-Identifier: Apache-2.0

mod common;

use std::fs;
use std::path::{Path, PathBuf};
use std::sync::Mutex;
use helonium::codegen::Target;
use helonium::ir::IrModule;
use helonium::loader::TestFilter;
use helonium::span::Diagnostic;
use helonium::{audit_project, check_project, check_source_with_opts, compile_project, test_project_jit_filtered, CompileTimings};

static TEST_LOCK: Mutex<()> = Mutex::new(());

fn temp_dir(name: &str) -> PathBuf {
    let p = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("target/helo_test_tmp")
        .join(format!("{}_{}", name, std::process::id()));
    let _ = fs::create_dir_all(&p);
    p
}

fn to_diags(res: Result<(CompileTimings, IrModule), Vec<Diagnostic>>) -> Vec<Diagnostic> {
    match res { Err(e) => e, Ok(_) => panic!("expected diagnostics") }
}

#[test]
fn v04_tree_shaking_dce_strips_external_pkg_to_zero_rt() {
    let _guard = TEST_LOCK.lock().unwrap_or_else(|e| e.into_inner());
    let dir = temp_dir("dce_zero_rt");
    let p = |s: &str| dir.join(s);
    let _ = fs::create_dir_all(p(".codernic/packages/math_util/src"));
    let _ = fs::create_dir_all(p("src"));

    let _ = fs::write(p("codernic-manifest.json"), r#"{"schema":"https://codernic.dev/schemas/manifest-v2.json","name":"app","version":"0.4.0","package_type":"application"}"#);
    let _ = fs::write(p(".codernic/packages/math_util/codernic-manifest.json"), r#"{"schema":"https://codernic.dev/schemas/manifest-v2.json","name":"math_util","version":"0.1.0","package_type":"software-package","capabilities":["fs"]}"#);
    let _ = fs::write(p(".codernic/packages/math_util/src/lib.hl"), "#[pure]\npub fn clamp_val(x: i64, lo: i64, hi: i64) -> i64 {\n    if x < lo { lo } else if x > hi { hi } else { x }\n}\n\npub fn unused_io_helper() -> bool {\n    fs::exists(\"unused_rodata_marker_xyz\")\n}\n");
    let _ = fs::write(p("src/main.hl"), "use math_util::clamp_val;\nfn main() {\n    let v = clamp_val(15, 0, 10);\n    assert_eq(v, 10);\n}\n");

    let (art, _, _) = compile_project(&dir, Target::host()).expect("compile failed");
    assert!(art.timings.tree_shake.kept_funcs < art.timings.tree_shake.total_funcs_before);
    assert!(!art.ir.uses_rt);
    assert!(!art.ir.strings.iter().any(|s| s.windows(24).any(|w| w == b"unused_rodata_marker_xyz")));

    let bin_path = p(format!("bin{}", Target::host().default_extension()).as_str());
    common::write_executable_atomic(&bin_path, &art.binary).unwrap();
    let out = common::exec_output_retry(&bin_path, &[]).expect("run bin failed");
    assert_eq!(out.status.code(), Some(0));
    let _ = fs::remove_dir_all(&dir);
}

#[test]
fn v04_coc_lockfile_integrity_and_blake3_vectors() {
    assert!(helonium::blake3::self_test());
    let dir = temp_dir("coc_lock");
    let p = |s: &str| dir.join(s);
    let _ = fs::create_dir_all(p(".codernic/packages/math_util/src"));
    let _ = fs::create_dir_all(p("src"));

    let _ = fs::write(p("codernic-manifest.json"), r#"{"schema":"https://codernic.dev/schemas/manifest-v2.json","name":"app","version":"0.4.0","package_type":"application"}"#);
    let _ = fs::write(p(".codernic/packages/math_util/codernic-manifest.json"), r#"{"schema":"https://codernic.dev/schemas/manifest-v2.json","name":"math_util","version":"0.1.0","package_type":"software-package","capabilities":["pure"]}"#);
    let lib_code = "#[pure]\npub fn clamp_val(x: i64) -> i64 { x }\n";
    let _ = fs::write(p(".codernic/packages/math_util/src/lib.hl"), lib_code);
    let _ = fs::write(p("src/main.hl"), "use math_util::clamp_val;\nfn main() { assert_eq(clamp_val(5), 5); }\n");

    let h = helonium::blake3::hash_hex(lib_code.as_bytes());
    let lock_json = format!(r#"{{"packages":{{"math_util":{{"file":"math_util/src/lib.hl","blake3":"{}"}}}}}}"#, h);
    let _ = fs::write(p("coc-lock.json"), lock_json);

    assert!(check_project(&dir).is_ok());
    let _ = fs::write(p(".codernic/packages/math_util/src/lib.hl"), "#[pure]\npub fn clamp_val(x: i64) -> i64 { 0 }\n");
    assert!(check_project(&dir).is_err());

    let mut big_fn = String::from("fn big_func() {\n");
    for _ in 0..45 { big_fn.push_str("    let x = 1;\n"); }
    big_fn.push_str("}\n");
    let errs = to_diags(helonium::check_source(&big_fn));
    assert!(errs.iter().any(|d| d.code == "O002"));
    let _ = fs::remove_dir_all(&dir);
}

#[test]
fn v04_hermetic_three_tier_test_pyramid_oracles() {
    let _guard = TEST_LOCK.lock().unwrap_or_else(|e| e.into_inner());
    let dir1 = temp_dir("pyramid_u");
    let _ = fs::create_dir_all(dir1.join("src"));
    let _ = fs::create_dir_all(dir1.join("tests/unit"));
    let _ = fs::write(dir1.join("src/main.hl"), "fn main() { println(\"ok\"); }\n");
    let _ = fs::write(dir1.join("tests/unit/u.unit.hl"), "#[test]\nfn test_u() { fs::exists(\"foo\"); }\n");
    let err1 = match audit_project(&dir1) { Err(e) => e.render(false), Ok(_) => panic!("expected O307") };
    assert!(err1.contains("O307"), "expected O307 in: {}", err1);
    let _ = fs::remove_dir_all(&dir1);

    let dir2 = temp_dir("pyramid_e");
    let _ = fs::create_dir_all(dir2.join("src"));
    let _ = fs::create_dir_all(dir2.join("mocks"));
    let _ = fs::create_dir_all(dir2.join("tests/e2e"));
    let _ = fs::write(dir2.join("src/main.hl"), "fn main() { println(\"ok\"); }\n");
    let _ = fs::write(dir2.join("mocks/m.mock.hl"), "pub struct M {}\n");
    let _ = fs::write(dir2.join("tests/e2e/e.e2e.hl"), "use mocks::m::M;\nfn test_e() {}\n");
    let err2 = match audit_project(&dir2) { Err(e) => e.render(false), Ok(_) => panic!("expected O308") };
    assert!(err2.contains("O308"), "expected O308 in: {}", err2);
    let _ = fs::remove_dir_all(&dir2);

    let app_dir = Path::new(env!("CARGO_MANIFEST_DIR")).join("examples/ai_guard_app");
    for (filter, expected_tests) in [
        (TestFilter::Unit, 3), (TestFilter::Integ, 1),
        (TestFilter::E2e, 3), (TestFilter::All, 7),
    ] {
        let (_, rep, code) = test_project_jit_filtered(&app_dir, filter).expect("test filter failed");
        assert_eq!(code, 0);
        assert_eq!(rep.test_count, expected_tests);
    }
}

#[test]
fn v04_argon_security_capabilities_and_ockham_engine() {
    let _guard = TEST_LOCK.lock().unwrap_or_else(|e| e.into_inner());
    let src1 = "fn main() { let _ = ockham::compress(\"hello\"); }\n";
    let e1 = to_diags(check_source_with_opts(src1, &[], 0x1F));
    assert!(e1.iter().any(|d| d.code == "E0610"));

    let src2 = "fn main() { let _ = deming::train(); }\n";
    let e2 = to_diags(check_source_with_opts(src2, &[], 0x1F));
    assert!(e2.iter().any(|d| d.code == "E0610"));

    let ockham_code = "fn main() {\n    let p = \"Evaluate customer transaction with high value balance verification urgently\";\n    let _c = ockham::compress(p);\n    let _b = ockham::fit_budget(p, 10);\n    let _r1 = ockham::tape_push(p);\n    let r2 = ockham::tape_push(p);\n    assert_eq(r2.starts_with(\"@ref:\"), true);\n    let s = ockham::stats_json();\n    assert_eq(s.contains(\"compressed_tokens\"), true);\n}\n";
    let (_, code) = helonium::run_source_jit_with_opts(ockham_code, &["ockham"], 0x1F, vec![]).expect("ockham jit failed");
    assert_eq!(code, 0);

    let s_sec = "fn main() { let _ = \"sk-live-1234567890abcdef1234\"; }\n";
    assert!(to_diags(check_source_with_opts(s_sec, &[], 0x1F)).iter().any(|d| d.code == "O501"));

    let s_cap = "#[capabilities(pure)]\nfn main() { fs::exists(\"foo\"); }\n";
    assert!(to_diags(check_source_with_opts(s_cap, &[], 0)).iter().any(|d| d.code == "O502"));

    let s_dlp = "fn main() { println(Secret::seal(\"x\")); }\n";
    assert!(to_diags(check_source_with_opts(s_dlp, &[], 0x1F)).iter().any(|d| d.code == "O503"));

    let s_seal_pure = "#[capabilities(pure)]\nfn main() { let _s = Secret::seal(\"x\"); }\n";
    assert!(check_source_with_opts(s_seal_pure, &[], 0).is_ok(), "Secret::seal must be allowed in pure scope");
    let s_env_pure = "#[capabilities(pure)]\nfn main() { let _s = argon::secret_env(\"AWS_KEY\"); }\n";
    assert!(
        to_diags(check_source_with_opts(s_env_pure, &[], 0)).iter().any(|d| d.code == "O502"),
        "argon::secret_env must require `sys` under O502"
    );
}
