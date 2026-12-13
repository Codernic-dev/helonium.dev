// SPDX-License-Identifier: Apache-2.0

use std::fs;
use std::io::Write;
use std::process::{Command, Stdio};

use helonium::coc::{CAP_FS, CAP_NET, CAP_STDIO, CAP_SYS};
use helonium::codegen::jit::execute_verified_hosted_module;
use helonium::rt::{is_op_allowed_by_mask, RtOp};
use helonium::{check_source, compile_verified_hosted_jit};

#[test]
fn v21_sys_exec_captures_stdout_stderr_and_exit_code() {
    let src = r#"
#[capabilities(sys)]
fn main() -> i64 {
    let mut ok_args: Vec<str> = Vec::new();
    ok_args.push("helo_ok");
    let res = sys::exec("echo", &ok_args);
    assert_eq(res.get_bool("ok"), true);
    assert_eq(res.get_i64("exit_code"), 0);
    assert_eq(res.get_str("stdout").contains("helo_ok"), true);

    let mut sh_args: Vec<str> = Vec::new();
    sh_args.push("-c");
    sh_args.push("printf out_msg; printf err_msg >&2; exit 7");
    let fail = sys::exec("sh", &sh_args);
    assert_eq(fail.get_bool("ok"), false);
    assert_eq(fail.get_i64("exit_code"), 7);
    assert_eq(fail.get_str("stdout"), "out_msg");
    assert_eq(fail.get_str("stderr"), "err_msg");
    0
}
"#;
    let (_, blob) = compile_verified_hosted_jit(src).expect("jit compile should succeed");
    assert_eq!(execute_verified_hosted_module(&blob).expect("jit run"), 0);
}

#[test]
fn v21_sys_exec_in_stdin_status_and_cwd() {
    let src = r#"
#[capabilities(sys, fs)]
fn main() -> i64 {
    let empty: Vec<str> = Vec::new();
    let in_res = sys::exec_in("pwd", &empty, "/tmp");
    assert_eq(in_res.get_bool("ok"), true);
    assert_eq(in_res.get_str("stdout").contains("tmp"), true);

    let pipe_res = sys::exec_stdin("cat", &empty, "", "hello-pipe");
    assert_eq(pipe_res.get_bool("ok"), true);
    assert_eq(pipe_res.get_str("stdout"), "hello-pipe");

    assert_eq(sys::exec_status("true", &empty), 0);
    assert_eq(sys::exec_status("false", &empty), 1);
    assert_eq(cli::cwd().len() > 0, true);
    0
}
"#;
    let (_, blob) = compile_verified_hosted_jit(src).expect("jit compile should succeed");
    assert_eq!(execute_verified_hosted_module(&blob).expect("jit run"), 0);
}

#[test]
fn v21_cli_read_stdin_end_to_end_via_helo_run() {
    let dir = std::env::temp_dir().join(format!("helo_stdin_e2e_{}", std::process::id()));
    let _ = fs::remove_dir_all(&dir);
    fs::create_dir_all(dir.join("src")).expect("create temp src");
    fs::write(dir.join("codernic-manifest.json"), "{\"name\":\"stdin_app\",\"version\":\"1.0.0\",\"capabilities\":[\"stdio\"]}").unwrap();
    fs::write(dir.join("src/main.hl"), "#[capabilities(stdio)]\nfn main() -> i64 {\n    let s = cli::read_stdin();\n    println(s);\n    0\n}\n").unwrap();

    let mut child = Command::new(env!("CARGO_BIN_EXE_helo"))
        .args(["run", dir.to_str().unwrap()])
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .expect("spawn helo run");
    child.stdin.take().unwrap().write_all(b"payload-42").unwrap();
    let out = child.wait_with_output().expect("wait helo run");
    let _ = fs::remove_dir_all(&dir);
    assert!(out.status.success(), "stderr: {}", String::from_utf8_lossy(&out.stderr));
    assert!(String::from_utf8_lossy(&out.stdout).contains("payload-42"));
}

#[test]
fn v21_sys_exec_enforces_o502_and_runtime_cap_mask() {
    let pure_exec = "#[capabilities(pure)]\nfn main() -> i64 {\n    let a: Vec<str> = Vec::new();\n    let _ = sys::exec(\"echo\", &a);\n    0\n}\n";
    let err_exec = check_source(pure_exec).err().expect("expected O502 for sys::exec");
    assert!(err_exec.iter().any(|d| d.code == "O502"), "expected O502: {err_exec:?}");

    let pure_stdin = "#[capabilities(pure)]\nfn main() -> i64 {\n    let _ = cli::read_stdin();\n    0\n}\n";
    let err_stdin = check_source(pure_stdin).err().expect("expected O502 for cli::read_stdin");
    assert!(err_stdin.iter().any(|d| d.code == "O502"), "expected O502: {err_stdin:?}");

    assert!(!is_op_allowed_by_mask(RtOp::SysExec as u32, CAP_FS | CAP_NET));
    assert!(is_op_allowed_by_mask(RtOp::SysExec as u32, CAP_SYS));
    assert!(!is_op_allowed_by_mask(RtOp::CliReadStdin as u32, CAP_SYS));
    assert!(is_op_allowed_by_mask(RtOp::CliReadStdin as u32, CAP_STDIO));
    assert!(!is_op_allowed_by_mask(RtOp::CliCwd as u32, CAP_SYS));
    assert!(is_op_allowed_by_mask(RtOp::CliCwd as u32, CAP_FS));
}
