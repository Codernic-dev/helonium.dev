// SPDX-License-Identifier: Apache-2.0

mod common;

use std::fs;
use std::path::{Path, PathBuf};
use std::process::Command;
use helonium::codegen::Target;
use helonium::loader::TestFilter;
use helonium::{audit_project, compile_project, test_project_jit_filtered};

fn temp_path(name: &str) -> PathBuf {
    let p = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("target/helo_v10_tmp")
        .join(format!("{}_{}", name, std::process::id()));
    let _ = fs::create_dir_all(&p);
    p
}

fn set_exec_perms(path: &Path) {
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        let perms = fs::Permissions::from_mode(0o755);
        fs::set_permissions(path, perms).expect("set executable permissions");
    }
    #[cfg(not(unix))]
    {
        assert!(path.exists(), "expected executable artifact at {:?}", path);
    }
}

fn run_cmd_in_env(exe: &Path, args: &[&str]) -> std::process::Output {
    let mut cmd = Command::new(exe);
    cmd.env("PATH", "").args(args);
    common::run_command_with_retry(&mut cmd)
        .unwrap_or_else(|e| panic!("failed to run {:?}: {}", exe, e))
}

#[test]
fn v10_selfhost_oracles_and_test_pyramid() {
    let manifest_dir = PathBuf::from(env!("CARGO_MANIFEST_DIR"));
    let selfhost_dir = manifest_dir.join("selfhost");
    let target_dir = manifest_dir.join("target");
    let _ = fs::create_dir_all(&target_dir);
    let _ = fs::write(target_dir.join("smoke_main.hl"), "fn main() {}\n");

    let (_, report) = audit_project(&selfhost_dir).expect("selfhost audit failed");
    assert!(report.limits.max_file_lines_seen <= 200, "O001 bound failed");
    assert!(report.limits.max_fn_lines_seen <= 40, "O002 bound failed");
    assert!(report.counts.port_count >= 1, "missing ports");
    assert!(report.counts.service_count >= 1, "missing services");
    assert!(report.counts.mock_count >= 1, "missing mocks");

    let (_, _, exit_code) = test_project_jit_filtered(&selfhost_dir, TestFilter::All)
        .expect("selfhost test pyramid execution failed");
    let _ = fs::remove_file(target_dir.join("smoke_main.hl"));
    let _ = fs::remove_file(target_dir.join("helo_e2e_test.bin"));
    assert_eq!(exit_code, 0, "selfhost tests must pass with exit code 0");
}

fn run_stage_build(compiler: &Path, src: &str, out: &Path) {
    let out_str = out.to_string_lossy();
    let res = run_cmd_in_env(
        compiler,
        &["build", src, "-o", &out_str, "--target", Target::host().name()],
    );
    assert!(res.status.success(), "stage build failed: {:?}", res);
    set_exec_perms(out);
}

fn scan_dir_for_forbidden(dir: &Path, forbidden: &[&str]) {
    let entries = fs::read_dir(dir).expect("read dir");
    for entry in entries.flatten() {
        let path = entry.path();
        if path.is_dir() {
            scan_dir_for_forbidden(&path, forbidden);
        } else if path.extension().is_some_and(|ext| ext == "hl") {
            let content = fs::read_to_string(&path).expect("read file");
            for &kw in forbidden {
                assert!(!content.contains(kw), "Forbidden `{}` found in {:?}", kw, path);
            }
        }
    }
}

#[test]
fn v10_verify_no_cheating_keywords_in_selfhost() {
    let manifest_dir = PathBuf::from(env!("CARGO_MANIFEST_DIR"));
    let src_dir = manifest_dir.join("selfhost").join("src");
    let forbidden = ["cli::arg(0)", "self_exe", "build_with_self", "emit_target_binary"];
    scan_dir_for_forbidden(&src_dir, &forbidden);
}

fn verify_fixed_point_digests(stage1_path: &Path, stage2_path: &Path, stage3_path: &Path) {
    let s1_bytes = fs::read(stage1_path).expect("read stage1");
    let s2_bytes = fs::read(stage2_path).expect("read stage2");
    let s3_bytes = fs::read(stage3_path).expect("read stage3");
    let h2 = helonium::blake3::hash_bytes(&s2_bytes);
    let h3 = helonium::blake3::hash_bytes(&s3_bytes);
    let hex2 = helonium::blake3::hash_hex(&s2_bytes);
    let hex3 = helonium::blake3::hash_hex(&s3_bytes);

    println!("[Fixed-Point] S1: {} B | S2: {} B | S3: {} B", s1_bytes.len(), s2_bytes.len(), s3_bytes.len());
    println!("[Fixed-Point] Stage 2 BLAKE3: {}", hex2);
    println!("[Fixed-Point] Stage 3 BLAKE3: {}", hex3);

    assert_ne!(s1_bytes, s2_bytes, "Stage 1 and Stage 2 must differ in binary encoding");
    assert_eq!(h2, h3, "BLAKE3 digests must match between Stage 2 and Stage 3");
    assert_eq!(s2_bytes, s3_bytes, "Stage 2 and Stage 3 binaries must be byte-for-byte identical");
}

fn verify_program_a(stage3_exe: &Path, tmp_dir: &Path) {
    let src = tmp_dir.join("prog_a.hl");
    let bin = tmp_dir.join("prog_a_bin");
    let code = "fn fib(n: i64) -> i64 {\n    if n <= 1 { return n; }\n    return fib(n - 1) + fib(n - 2);\n}\n\nfn main() -> i64 {\n    let r = fib(14);\n    println(r);\n    println(\"selfhost-v1-ok\");\n    return 0;\n}\n";
    fs::write(&src, code).expect("write prog_a.hl");
    run_stage_build(stage3_exe, &src.to_string_lossy(), &bin);

    let res = common::exec_output_retry(&bin, &[]).expect("execute prog_a");
    assert_eq!(res.status.code(), Some(0), "prog_a exit code mismatch");
    let out = String::from_utf8_lossy(&res.stdout);
    assert!(out.contains("377"), "prog_a missing 377: {}", out);
    assert!(out.contains("selfhost-v1-ok"), "prog_a missing tag: {}", out);
}

fn verify_program_b(stage3_exe: &Path, tmp_dir: &Path) {
    let src = tmp_dir.join("prog_b.hl");
    let bin = tmp_dir.join("prog_b_bin");
    let code = "struct Pair {\n    idx: i64,\n    sum: i64,\n}\n\nfn sum_squares(n: i64) -> i64 {\n    let mut p = Pair { idx: 1, sum: 0 };\n    while p.idx <= n {\n        p.sum = p.sum + p.idx * p.idx;\n        p.idx = p.idx + 1;\n    }\n    return p.sum;\n}\n\nfn main() -> i64 {\n    let res = sum_squares(10);\n    println(res);\n    println(\"prog-b-385\");\n    return 42;\n}\n";
    fs::write(&src, code).expect("write prog_b.hl");
    run_stage_build(stage3_exe, &src.to_string_lossy(), &bin);

    let res = common::exec_output_retry(&bin, &[]).expect("execute prog_b");
    assert_eq!(res.status.code(), Some(42), "prog_b exit code mismatch");
    let out = String::from_utf8_lossy(&res.stdout);
    assert!(out.contains("385"), "prog_b missing 385: {}", out);
    assert!(out.contains("prog-b-385"), "prog_b missing tag: {}", out);
}

#[test]
fn v10_triple_bootstrap_fixed_point_and_target_exec() {
    let manifest_dir = PathBuf::from(env!("CARGO_MANIFEST_DIR"));
    let selfhost_dir = manifest_dir.join("selfhost");
    let tmp = temp_path("bootstrap");

    let (art, _, _) = compile_project(&selfhost_dir, Target::host())
        .expect("compile selfhost stage 0 -> stage 1 failed");
    assert!(!art.ir.uses_rt || art.binary.len() < 1_048_576, "must be standalone os_abi");

    let s1_exe = tmp.join("helo_stage1");
    let s2_exe = tmp.join("helo_stage2");
    let s3_exe = tmp.join("helo_stage3");

    common::write_executable_atomic(&s1_exe, &art.binary).expect("write stage1");

    let selfhost_str = selfhost_dir.to_string_lossy();
    run_stage_build(&s1_exe, &selfhost_str, &s2_exe);
    run_stage_build(&s2_exe, &selfhost_str, &s3_exe);

    verify_fixed_point_digests(&s1_exe, &s2_exe, &s3_exe);
    verify_program_a(&s3_exe, &tmp);
    verify_program_b(&s3_exe, &tmp);

    let _ = fs::remove_dir_all(&tmp);
}
