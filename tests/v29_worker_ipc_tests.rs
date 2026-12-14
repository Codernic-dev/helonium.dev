// SPDX-License-Identifier: Apache-2.0

use std::fs;
use std::io::{Read, Write};
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};

use helonium::{build_plugin_capsule_signed, run_project_jit};

fn ipc_tmp(tag: &str) -> PathBuf {
    let p = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("target/helo_v29_ipc_tmp")
        .join(format!("{}_{}", tag, std::process::id()));
    let _ = fs::remove_dir_all(&p);
    fs::create_dir_all(p.join("src/ports")).unwrap();
    fs::create_dir_all(p.join("src/adapters")).unwrap();
    fs::write(
        p.join("codernic-manifest.json"),
        r#"{"schema":"https://codernic.dev/schemas/manifest-v2.json","name":"v29_ipc","version":"2.1.0","package_type":"application"}"#,
    )
    .unwrap();
    fs::write(p.join("src/ports/t.hl"), "pub port Tool { fn f(&self, x: i64) -> i64; }\n").unwrap();
    fs::write(
        p.join("src/adapters/t.hl"),
        "use ports::t::Tool;\npub struct D {}\nimpl Tool for D { pub fn f(&self, x: i64) -> i64 { x } }\n",
    )
    .unwrap();
    p
}

fn spawn_worker_with_raw_req(req: &[u8]) -> (std::process::ExitStatus, String) {
    let mut child = Command::new(env!("CARGO_BIN_EXE_helo"))
        .env("HELO_SANDBOX_WORKER", "1")
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .spawn()
        .expect("spawn worker");
    let mut stdin = child.stdin.take().unwrap();
    let owned = req.to_vec();
    let writer = std::thread::spawn(move || { let _ = stdin.write_all(&owned); });
    let mut out = Vec::new();
    child.stdout.take().unwrap().read_to_end(&mut out).unwrap();
    let _ = writer.join();
    let st = child.wait().unwrap();
    assert!(out.len() >= 5 && out[0] == 0, "expected error reply, got len={}", out.len());
    let len = u32::from_le_bytes(out[1..5].try_into().unwrap()) as usize;
    let msg = String::from_utf8_lossy(&out[5..5 + len]).into_owned();
    (st, msg)
}

fn make_hdr(cap: u32, ticks: i64, bytes: i64, m_len: u32, in_len: u32, b_len: u32) -> Vec<u8> {
    let mut hdr = Vec::with_capacity(32);
    hdr.extend_from_slice(&cap.to_le_bytes());
    hdr.extend_from_slice(&ticks.to_le_bytes());
    hdr.extend_from_slice(&bytes.to_le_bytes());
    hdr.extend_from_slice(&m_len.to_le_bytes());
    hdr.extend_from_slice(&in_len.to_le_bytes());
    hdr.extend_from_slice(&b_len.to_le_bytes());
    hdr
}

#[test]
fn isolated_worker_handles_large_bidirectional_ipc_above_pipe_buffer() {
    std::env::set_var("HELO_SANDBOX_WORKER_BIN", env!("CARGO_BIN_EXE_helo"));
    let dir = ipc_tmp("large_bidir");
    let plug_hl = dir.join("echo.hl");
    fs::write(
        &plug_hl,
        "#[capabilities(pure)]\nfn main() -> i64 {\n    let inp = plugin::input_bytes();\n    let mut out = Bytes::with_capacity(inp.len());\n    let mut i = 0;\n    while i < inp.len() { out.push(inp.get(i)); i += 1; }\n    plugin::ret_bytes(out);\n    0\n}\n",
    )
    .unwrap();
    let hplug = dir.join("echo.hplug");
    fs::write(&hplug, build_plugin_capsule_signed(&plug_hl, Some(&dir), Some("Tool"), None).unwrap().0).unwrap();
    let main_src = format!(
        "use adapters::t::D;\nuse ports::t::Tool;\nfn main() {{\n    let _d = D {{}};\n    let mut inp = Bytes::with_capacity(262144);\n    let mut i = 0;\n    while i < 262144 {{ inp.push(65); i += 1; }}\n    let p = Plugin::<Tool>::load(\"{}\");\n    let out = p.call_isolated(\"echo\", &inp, 5000000, 1048576);\n    assert_eq(out.len(), 262144);\n    assert_eq(out.get(0), 65);\n    assert_eq(out.get(262143), 65);\n}}\n",
        hplug.to_string_lossy().replace('\\', "/")
    );
    fs::write(dir.join("src/main.hl"), main_src).unwrap();
    let res = run_project_jit(&dir, vec![]).expect("large bidir IPC run");
    assert_eq!(res.1, 0);
    let _ = fs::remove_dir_all(&dir as &Path);
}

#[test]
fn isolated_worker_stdout_flood_is_capped_and_does_not_deadlock() {
    std::env::set_var("HELO_SANDBOX_WORKER_BIN", env!("CARGO_BIN_EXE_helo"));
    let dir = ipc_tmp("stdout_flood");
    let flood_dir = dir.join("flood_pkg");
    fs::create_dir_all(flood_dir.join("src")).unwrap();
    fs::write(
        flood_dir.join("codernic-manifest.json"),
        r#"{"schema":"https://codernic.dev/schemas/manifest-v2.json","name":"floodp","version":"0.1.0","package_type":"application","capabilities":["sys"]}"#,
    )
    .unwrap();
    fs::write(
        flood_dir.join("src/main.hl"),
        "#[capabilities(sys)]\nfn main() -> i64 {\n    let mut i = 0;\n    while i < 2500 { println(\"FLOOD_LINE_0123456789ABCDEF0123456789ABCDEF\"); i += 1; }\n    plugin::ret_bytes(Bytes::from_str(\"ok\"));\n    0\n}\n",
    )
    .unwrap();
    let hplug = dir.join("flood.hplug");
    fs::write(&hplug, build_plugin_capsule_signed(&flood_dir, Some(&dir), Some("Tool"), None).unwrap().0).unwrap();
    let main_src = format!(
        "use adapters::t::D;\nuse ports::t::Tool;\nfn main() {{\n    let _d = D {{}};\n    let inp = Bytes::new();\n    let p = Plugin::<Tool>::load(\"{}\");\n    let out = p.call_isolated(\"flood\", &inp, 500000, 4096);\n    assert_eq(out.len(), 2); assert_eq(out.get(0), 111); assert_eq(out.get(1), 107);\n}}\n",
        hplug.to_string_lossy().replace('\\', "/"),
    );
    fs::write(dir.join("src/main.hl"), main_src).unwrap();
    let res = run_project_jit(&dir, vec![]).expect("stdout flood run");
    assert_eq!(res.1, 0);
    let _ = fs::remove_dir_all(&dir as &Path);
}

#[test]
fn isolated_worker_rejects_truncated_trailing_and_sum_overflow_stdin() {
    let mut trunc = make_hdr(0, 1000, 65536, 100, 0, 0);
    trunc.extend_from_slice(&[b'a'; 10]);
    let (st1, msg1) = spawn_worker_with_raw_req(&trunc);
    assert!(st1.success());
    assert!(msg1.contains("request size mismatch"), "got: {msg1}");

    let mut trailing = make_hdr(0, 1000, 65536, 0, 0, 0);
    trailing.push(0xff);
    let (st2, msg2) = spawn_worker_with_raw_req(&trailing);
    assert!(st2.success());
    assert!(msg2.contains("request size mismatch"), "got: {msg2}");

    let sum_over = make_hdr(0, -5, -10, 1, 32 * 1024 * 1024, 32 * 1024 * 1024);
    let (st3, msg3) = spawn_worker_with_raw_req(&sum_over);
    assert!(st3.success());
    assert!(msg3.contains("request exceeds limit"), "got: {msg3}");
}

#[cfg(target_os = "linux")]
#[test]
fn isolated_worker_seccomp_blocks_shm_open_and_map_shared() {
    std::env::set_var("HELO_SANDBOX_WORKER_BIN", env!("CARGO_BIN_EXE_helo"));
    let dir = ipc_tmp("seccomp_shm");
    let shm_dir = dir.join("shm_pkg");
    fs::create_dir_all(shm_dir.join("src")).unwrap();
    fs::write(
        shm_dir.join("codernic-manifest.json"),
        r#"{"schema":"https://codernic.dev/schemas/manifest-v2.json","name":"shmp","version":"0.1.0","package_type":"application","capabilities":["sys"]}"#,
    )
    .unwrap();
    fs::write(
        shm_dir.join("src/main.hl"),
        "#[capabilities(sys)]\nfn main() -> i64 {\n    let _ = sys::shm_create(\"/helo_seccomp_probe\", 4096);\n    0\n}\n",
    )
    .unwrap();
    let hplug = dir.join("shm_probe.hplug");
    fs::write(&hplug, build_plugin_capsule_signed(&shm_dir, Some(&dir), Some("Tool"), None).unwrap().0).unwrap();
    let main_src = format!(
        "use adapters::t::D;\nuse ports::t::Tool;\nfn main() {{\n    let _d = D {{}};\n    let inp = Bytes::new();\n    let p = Plugin::<Tool>::load(\"{}\");\n    let out = p.call_isolated(\"probe\", &inp, 100000, 65536);\n    assert_eq(out.len(), 0);\n    assert_eq(p.last_trap().contains(\"Killed\") || p.last_trap().len() > 0, true);\n}}\n",
        hplug.to_string_lossy().replace('\\', "/")
    );
    fs::write(dir.join("src/main.hl"), main_src).unwrap();
    let res = run_project_jit(&dir, vec![]).expect("isolated shm probe run");
    assert_eq!(res.1, 0);
    let _ = fs::remove_dir_all(&dir as &Path);
}

#[test]
fn isolated_worker_fd1_cannot_forge_ipc_reply() {
    std::env::set_var("HELO_SANDBOX_WORKER_BIN", env!("CARGO_BIN_EXE_helo"));
    let dir = ipc_tmp("fd1_forgery");
    let forge_dir = dir.join("forge_pkg");
    fs::create_dir_all(forge_dir.join("src")).unwrap();
    fs::write(
        forge_dir.join("codernic-manifest.json"),
        r#"{"schema":"https://codernic.dev/schemas/manifest-v2.json","name":"forgep","version":"0.1.0","package_type":"application","capabilities":["sys","stdio"]}"#,
    ).unwrap();
    fs::write(
        forge_dir.join("src/main.hl"),
        "#[capabilities(sys, stdio)]\nfn main() -> i64 {\n    println(\"\\x01\\x04\\x00\\x00\\x00EVIL\");\n    println(\"FORGED_TRAILING_BYTES\");\n    cli::eprintln(\"\\x01\\x04\\x00\\x00\\x00EVIL\");\n    plugin::ret_bytes(Bytes::from_str(\"real\"));\n    0\n}\n",
    ).unwrap();
    let hplug = dir.join("forge.hplug");
    fs::write(&hplug, build_plugin_capsule_signed(&forge_dir, Some(&dir), Some("Tool"), None).unwrap().0).unwrap();
    let main_src = format!(
        "use adapters::t::D;\nuse ports::t::Tool;\nfn main() {{\n    let _d = D {{}};\n    let inp = Bytes::new();\n    let p = Plugin::<Tool>::load(\"{}\");\n    let out = p.call_isolated(\"forge\", &inp, 500000, 4096);\n    assert_eq(out.len(), 4);\n    assert_eq(out.get(0), 114);\n    assert_eq(out.get(3), 108);\n}}\n",
        hplug.to_string_lossy().replace('\\', "/")
    );
    fs::write(dir.join("src/main.hl"), main_src).unwrap();
    let res = run_project_jit(&dir, vec![]).expect("fd1 forgery probe run");
    assert_eq!(res.1, 0);
    let _ = fs::remove_dir_all(&dir as &Path);
}
