// SPDX-License-Identifier: Apache-2.0
#![allow(dead_code)]

use std::fs;
use std::io::ErrorKind;
use std::path::{Path, PathBuf};
use std::process::{Command, Output};
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::Mutex;
use std::time::Duration;
use helonium::codegen::Target;
use helonium::compile_source;

pub static JIT_ARGS_LOCK: Mutex<()> = Mutex::new(());
static TMP_BIN_SEQ: AtomicU64 = AtomicU64::new(0);

pub fn make_work_dir(name: &str) -> PathBuf {
    let dir = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("target")
        .join("helo_test_tmp")
        .join(format!("{}_{}", name, std::process::id()));
    let _ = fs::create_dir_all(&dir);
    dir
}

pub fn write_executable_atomic(path: &Path, bytes: &[u8]) -> std::io::Result<()> {
    let seq = TMP_BIN_SEQ.fetch_add(1, Ordering::Relaxed);
    let fname = path.file_name().and_then(|s| s.to_str()).unwrap_or("bin");
    let tmp = path.with_file_name(format!(".{}.{}.{}.tmp", fname, std::process::id(), seq));
    fs::write(&tmp, bytes)?;
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        if let Err(e) = fs::set_permissions(&tmp, fs::Permissions::from_mode(0o755)) {
            let _ = fs::remove_file(&tmp);
            return Err(e);
        }
    }
    if let Err(e) = fs::rename(&tmp, path) {
        let _ = fs::remove_file(&tmp);
        return Err(e);
    }
    Ok(())
}

pub fn run_command_with_retry(cmd: &mut Command) -> std::io::Result<Output> {
    for attempt in 0..9u64 {
        match cmd.output() {
            Ok(out) => return Ok(out),
            Err(e) if e.kind() == ErrorKind::ExecutableFileBusy || e.raw_os_error() == Some(26) => {
                std::thread::sleep(Duration::from_millis(5 * (attempt + 1).min(4)));
            }
            Err(e) => return Err(e),
        }
    }
    cmd.output()
}

pub fn exec_output_retry(path: &Path, args: &[&str]) -> std::io::Result<Output> {
    let mut cmd = Command::new(path);
    cmd.args(args);
    run_command_with_retry(&mut cmd)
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
