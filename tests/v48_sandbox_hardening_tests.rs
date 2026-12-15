// SPDX-License-Identifier: Apache-2.0

use std::io::{Read, Write};
use std::process::{Command, ExitStatus, Stdio};

use helonium::rt::crypto::hmac_sha256;

fn signed_ipc_req(limits: (u32, i64, i64), method: &str, input: &[u8], blob: &[u8], key: &[u8; 32]) -> Vec<u8> {
    let (cap_mask, max_ticks, max_bytes) = limits;
    let mut req = Vec::with_capacity(64 + method.len() + input.len() + blob.len());
    req.extend_from_slice(&cap_mask.to_le_bytes());
    req.extend_from_slice(&max_ticks.to_le_bytes());
    req.extend_from_slice(&max_bytes.to_le_bytes());
    req.extend_from_slice(&(method.len() as u32).to_le_bytes());
    req.extend_from_slice(&(input.len() as u32).to_le_bytes());
    req.extend_from_slice(&(blob.len() as u32).to_le_bytes());
    req.extend_from_slice(method.as_bytes());
    req.extend_from_slice(input);
    req.extend_from_slice(blob);
    let mac = hmac_sha256(key, &req);
    req.extend_from_slice(&mac);
    req
}

fn spawn_worker(req: &[u8], key_hex: &str, ipc_fd2: bool) -> (ExitStatus, Vec<u8>) {
    let mut cmd = Command::new(env!("CARGO_BIN_EXE_helo"));
    cmd.env_clear()
        .env("HELO_SANDBOX_WORKER", "1")
        .env("HELO_SANDBOX_PROV_KEY", key_hex)
        .stdin(Stdio::piped());
    if ipc_fd2 {
        cmd.env("HELO_SANDBOX_IPC_FD", "2")
            .stdout(Stdio::null())
            .stderr(Stdio::piped());
    } else {
        cmd.stdout(Stdio::piped()).stderr(Stdio::null());
    }
    let mut child = cmd.spawn().expect("spawn sandbox worker");
    child.stdin.take().unwrap().write_all(req).unwrap();
    let mut out = Vec::new();
    if ipc_fd2 {
        child.stderr.take().unwrap().read_to_end(&mut out).unwrap();
    } else {
        child.stdout.take().unwrap().read_to_end(&mut out).unwrap();
    }
    let status = child.wait().unwrap();
    (status, out)
}

fn minimal_ret_blob() -> Vec<u8> {
    let mut blob = vec![0u8; 64];
    blob[24..32].copy_from_slice(&40u64.to_le_bytes());
    #[cfg(target_arch = "x86_64")]
    blob[40..43].copy_from_slice(&[0x31, 0xc0, 0xc3]);
    #[cfg(target_arch = "aarch64")]
    blob[40..48].copy_from_slice(&[0x00, 0x00, 0x80, 0xd2, 0xc0, 0x03, 0x5f, 0xd6]);
    blob
}

#[test]
fn worker_rejects_trailing_ipc_bytes_and_frames_stderr_ipc_fd2() {
    let key = [0x71u8; 32];
    let key_hex: String = key.iter().map(|b| format!("{b:02x}")).collect();
    let blob = minimal_ret_blob();

    let ok_req = signed_ipc_req((0, 100_000, 65_536), "run", b"ok", &blob, &key);
    let (st_ok, out_ok) = spawn_worker(&ok_req, &key_hex, true);
    assert!(st_ok.success());
    assert!(out_ok.len() >= 5 && out_ok[0] == 1, "expected ok frame on stderr fd 2");

    let mut trailing_req = ok_req;
    trailing_req.push(0xaa);
    let (st_bad, out_bad) = spawn_worker(&trailing_req, &key_hex, true);
    assert!(st_bad.success());
    assert!(out_bad.len() >= 5 && out_bad[0] == 0);
    let len = u32::from_le_bytes(out_bad[1..5].try_into().unwrap()) as usize;
    let msg = String::from_utf8_lossy(&out_bad[5..5 + len]);
    assert_eq!(msg, "SandboxError: request size mismatch");
}

#[cfg(all(target_os = "linux", target_arch = "x86_64"))]
#[test]
fn linux_seccomp_kills_privilege_and_namespace_syscalls() {
    let key = [0x82u8; 32];
    let key_hex: String = key.iter().map(|b| format!("{b:02x}")).collect();
    let blocked = [
        103u32, 135, 154, 155, 166, 167, 169, 172, 173, 175, 248, 249, 250, 272, 308, 313, 436,
    ];
    for nr in blocked {
        let b = nr.to_le_bytes();
        let code = [0xb8, b[0], b[1], b[2], b[3], 0x0f, 0x05, 0x31, 0xc0, 0xc3];
        let mut blob = vec![0u8; 64];
        blob[24..32].copy_from_slice(&40u64.to_le_bytes());
        blob[40..40 + code.len()].copy_from_slice(&code);
        let req = signed_ipc_req((0, 100_000, 65_536), "", &[], &blob, &key);
        let (status, out) = spawn_worker(&req, &key_hex, true);
        assert!(!status.success(), "syscall {nr} must be killed by seccomp");
        assert!(out.is_empty(), "killed syscall {nr} must not emit reply");
    }
}
