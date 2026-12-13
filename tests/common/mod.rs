// SPDX-License-Identifier: Apache-2.0
#![allow(dead_code)]

use std::fs;
use std::path::PathBuf;
use std::process::Command;
use std::sync::Mutex;
use helonium::codegen::Target;
use helonium::compile_source;

pub static JIT_ARGS_LOCK: Mutex<()> = Mutex::new(());

pub fn make_work_dir(name: &str) -> PathBuf {
    let dir = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("target")
        .join("helo_test_tmp")
        .join(format!("{}_{}", name, std::process::id()));
    let _ = fs::create_dir_all(&dir);
    dir
}

pub fn compile_and_run_host_with_args(name: &str, src: &str, args: &[&str]) -> (i32, String) {
    let art = match compile_source(src, Target::host()) {
        Ok(a) => a,
        Err(e) => panic!("expected program to compile cleanly: {:?}", e),
    };
    let dir = make_work_dir(name);
    let path = dir.join(format!("bin{}", Target::host().default_extension()));
    let _ = fs::write(&path, &art.binary);
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        if let Ok(meta) = fs::metadata(&path) {
            let mut p = meta.permissions();
            p.set_mode(0o755);
            let _ = fs::set_permissions(&path, p);
        }
    }
    let out = match Command::new(&path).args(args).output() {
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
