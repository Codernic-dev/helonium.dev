// SPDX-License-Identifier: Apache-2.0

use std::fs::{self, OpenOptions};
use std::io::{ErrorKind, Write};
use std::path::{Path, PathBuf};
use std::process::{Command, ExitStatus, Output};
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::Duration;

static TMP_EXEC_SEQ: AtomicU64 = AtomicU64::new(0);

/// RAII guard that deletes a temporary executable file on drop.
pub struct TempExecGuard(pub PathBuf);

impl Drop for TempExecGuard {
    fn drop(&mut self) {
        let _ = fs::remove_file(&self.0);
    }
}

/// Allocates a unique `0o700` temporary executable in `std::env::temp_dir()` via `create_new`.
pub fn write_unique_temp_exec(prefix: &str, ext: &str, bytes: &[u8]) -> Result<TempExecGuard, String> {
    let dir = std::env::temp_dir();
    for _ in 0..8 {
        let seq = TMP_EXEC_SEQ.fetch_add(1, Ordering::Relaxed);
        let path = dir.join(format!("{prefix}_{}_{}{}", std::process::id(), seq, ext));
        let mut opts = OpenOptions::new();
        opts.write(true).create_new(true);
        #[cfg(unix)]
        {
            use std::os::unix::fs::OpenOptionsExt;
            opts.mode(0o700);
        }
        match opts.open(&path) {
            Ok(mut f) => {
                let guard = TempExecGuard(path);
                f.write_all(bytes).and_then(|()| f.flush()).map_err(|e| e.to_string())?;
                return Ok(guard);
            }
            Err(e) if e.kind() == ErrorKind::AlreadyExists => continue,
            Err(e) => return Err(e.to_string()),
        }
    }
    Err("failed to allocate unique temporary executable".to_string())
}

/// Atomically writes an executable via sibling temp file, `0o755` chmod, and rename.
pub fn write_executable_atomic(path: &Path, bytes: &[u8]) -> std::io::Result<()> {
    let seq = TMP_EXEC_SEQ.fetch_add(1, Ordering::Relaxed);
    let fname = path.file_name().and_then(|s| s.to_str()).unwrap_or("bin");
    let tmp = path.with_file_name(format!(".{}.{}.{}.tmp", fname, std::process::id(), seq));
    if let Err(e) = fs::write(&tmp, bytes) {
        let _ = fs::remove_file(&tmp);
        return Err(e);
    }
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

fn is_etxtbsy(err: &std::io::Error) -> bool {
    err.kind() == ErrorKind::ExecutableFileBusy || err.raw_os_error() == Some(26)
}

fn retry_etxtbsy<T>(mut op: impl FnMut() -> std::io::Result<T>) -> std::io::Result<T> {
    for attempt in 0..9u64 {
        match op() {
            Ok(val) => return Ok(val),
            Err(ref e) if is_etxtbsy(e) => {
                std::thread::sleep(Duration::from_millis(5 * (attempt + 1).min(4)));
            }
            Err(e) => return Err(e),
        }
    }
    op()
}

/// Runs `cmd.status()` with bounded backoff retries on `ETXTBSY`.
pub fn exec_status_retry(cmd: &mut Command) -> std::io::Result<ExitStatus> {
    retry_etxtbsy(|| cmd.status())
}

/// Runs `cmd.output()` with bounded backoff retries on `ETXTBSY`.
pub fn exec_output_retry(cmd: &mut Command) -> std::io::Result<Output> {
    retry_etxtbsy(|| cmd.output())
}

#[cfg(test)]
mod tests {
    use super::{write_executable_atomic, write_unique_temp_exec};

    #[test]
    fn unique_temp_exec_and_atomic_write_enforce_permissions_and_cleanup() {
        let path = {
            let guard = write_unique_temp_exec("helo_os_exec_test", ".bin", b"elf-payload").unwrap();
            assert!(guard.0.is_file());
            #[cfg(unix)]
            {
                use std::os::unix::fs::PermissionsExt;
                let mode = std::fs::metadata(&guard.0).unwrap().permissions().mode() & 0o777;
                assert_eq!(mode, 0o700);
            }
            guard.0.clone()
        };
        assert!(!path.exists(), "TempExecGuard must delete temp file on drop");

        let dir = std::env::temp_dir().join(format!("helo_atomic_dir_{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let target = dir.join("out_bin");
        write_executable_atomic(&target, b"v1").unwrap();
        write_executable_atomic(&target, b"v2").unwrap();
        assert_eq!(std::fs::read(&target).unwrap(), b"v2");
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            let mode = std::fs::metadata(&target).unwrap().permissions().mode() & 0o777;
            assert_eq!(mode, 0o755);
        }
        let _ = std::fs::remove_dir_all(&dir);
    }
}
