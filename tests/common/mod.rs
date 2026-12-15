// SPDX-License-Identifier: Apache-2.0
#![allow(dead_code)]

use std::fs;
use std::path::{Path, PathBuf};
use std::process::{Command, Output};
use std::sync::Mutex;
use helonium::codegen::Target;
use helonium::compile_source;
use helonium::os_exec;

pub static JIT_ARGS_LOCK: Mutex<()> = Mutex::new(());

pub fn make_work_dir(name: &str) -> PathBuf {
    let dir = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("target")
        .join("helo_test_tmp")
        .join(format!("{}_{}", name, std::process::id()));
    let _ = fs::create_dir_all(&dir);
    dir
}

pub fn write_executable_atomic(path: &Path, bytes: &[u8]) -> std::io::Result<()> {
    os_exec::write_executable_atomic(path, bytes)
}

pub fn run_command_with_retry(cmd: &mut Command) -> std::io::Result<Output> {
    os_exec::exec_output_retry(cmd)
}

pub fn exec_output_retry(path: &Path, args: &[&str]) -> std::io::Result<Output> {
    let mut cmd = Command::new(path);
    cmd.args(args);
    os_exec::exec_output_retry(&mut cmd)
}

pub fn compile_and_run_host_with_args(name: &str, src: &str, args: &[&str]) -> (i32, String) {
    let art = match compile_source(src, Target::host()) {
        Ok(a) => a,
        Err(e) => panic!("expected program to compile cleanly: {:?}", e),
    };
    let dir = make_work_dir(name);
    let path = dir.join(format!("bin{}", Target::host().default_extension()));
    if let Err(e) = write_executable_atomic(&path, &art.binary) {
        panic!("failed to write native binary: {}", e);
    }
    let out = match exec_output_retry(&path, args) {
        Ok(o) => o,
        Err(e) => panic!("failed to execute native binary: {}", e),
    };
    let _ = fs::remove_dir_all(&dir);
    (
        out.status.code().unwrap_or(-1),
        String::from_utf8_lossy(&out.stdout).into_owned(),
    )
}

pub fn compile_and_run_host(name: &str, src: &str) -> (i32, String) {
    compile_and_run_host_with_args(name, src, &[])
}
