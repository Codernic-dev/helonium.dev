// SPDX-License-Identifier: Apache-2.0

use std::fs;
use std::io::{Read, Write};
use std::path::{Path, PathBuf};
use std::process::{Command, ExitStatus, Stdio};

use helonium::rt::crypto::hmac_sha256;
use helonium::{build_plugin_capsule_signed, run_project_jit};

fn build_signed_ipc_req(
    limits: (u32, i64, i64), method: &str, input: &[u8], blob: &[u8], key: &[u8; 32],
) -> Vec<u8> {
    let (cap_mask, max_ticks, max_bytes) = limits;
    let mut req = Vec::with_capacity(64 + method.len() + input.len() + blob.len());
    req.extend_from_slice(&cap_mask.to_le_bytes());
    req.extend_from_slice(&max_ticks.max(0).to_le_bytes());
    req.extend_from_slice(&max_bytes.max(0).to_le_bytes());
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

fn spawn_raw_worker(req: &[u8], prov_key_hex: Option<&str>) -> (ExitStatus, u8, String) {
    let mut cmd = Command::new(env!("CARGO_BIN_EXE_helo"));
    cmd.env("HELO_SANDBOX_WORKER", "1");
    if let Some(k) = prov_key_hex {
        cmd.env("HELO_SANDBOX_PROV_KEY", k);
    }
    let mut child = cmd
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .spawn()
        .expect("spawn sandbox worker");
    child.stdin.take().unwrap().write_all(req).unwrap();
    let mut out = Vec::new();
    child.stdout.take().unwrap().read_to_end(&mut out).unwrap();
    let status = child.wait().unwrap();
    assert!(out.len() >= 5, "expected framed reply, got {} bytes", out.len());
    let len = u32::from_le_bytes(out[1..5].try_into().unwrap()) as usize;
    let msg = String::from_utf8_lossy(&out[5..5 + len]).into_owned();
    (status, out[0], msg)
}

fn minimal_valid_jit_blob() -> Vec<u8> {
    let mut blob = vec![0u8; 64];
    blob[24..32].copy_from_slice(&40u64.to_le_bytes());
    #[cfg(target_arch = "x86_64")]
    {
        blob[40..43].copy_from_slice(&[0x31, 0xc0, 0xc3]);
    }
    #[cfg(target_arch = "aarch64")]
    {
        blob[40..48].copy_from_slice(&[0x00, 0x00, 0x80, 0xd2, 0xc0, 0x03, 0x5f, 0xd6]);
    }
    blob
}

#[test]
fn isolated_worker_round_trip_with_provenance_verification() {
    std::env::set_var("HELO_SANDBOX_WORKER_BIN", env!("CARGO_BIN_EXE_helo"));
    let dir: PathBuf = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("target/helo_v47_prov_tmp")
        .join(format!("roundtrip_{}", std::process::id()));
    let _ = fs::remove_dir_all(&dir);
    fs::create_dir_all(dir.join("src/ports")).unwrap();
    fs::create_dir_all(dir.join("src/adapters")).unwrap();
    fs::write(
        dir.join("codernic-manifest.json"),
        r#"{"schema":"https://codernic.dev/schemas/manifest-v2.json","name":"v47_prov","version":"2.1.0","package_type":"application"}"#,
    )
    .unwrap();
    fs::write(dir.join("src/ports/t.hl"), "pub port Tool { fn f(&self, x: i64) -> i64; }\n").unwrap();
    fs::write(
        dir.join("src/adapters/t.hl"),
        "use ports::t::Tool;\npub struct D {}\nimpl Tool for D { pub fn f(&self, x: i64) -> i64 { x } }\n",
    )
    .unwrap();
    let plug_hl = dir.join("ok.hl");
    fs::write(
        &plug_hl,
        "#[capabilities(pure)]\nfn main() -> i64 { plugin::ret_bytes(Bytes::from_str(\"ok-prov\")); 0 }\n",
    )
    .unwrap();
    let hplug = dir.join("ok.hplug");
    fs::write(&hplug, build_plugin_capsule_signed(&plug_hl, Some(&dir), Some("Tool"), None).unwrap().0).unwrap();
    let main_src = format!(
        "use adapters::t::D;\nuse ports::t::Tool;\nfn main() {{\n    let _d = D {{}};\n    let inp = Bytes::new();\n    let p = Plugin::<Tool>::load(\"{}\");\n    let out = p.call_isolated(\"ok\", &inp, 100000, 65536);\n    assert_eq(out.to_utf8(), \"ok-prov\");\n}}\n",
        hplug.to_string_lossy().replace('\\', "/")
    );
    fs::write(dir.join("src/main.hl"), main_src).unwrap();
    let res = run_project_jit(&dir, vec![]).expect("isolated provenance roundtrip");
    assert_eq!(res.1, 0);
    let _ = fs::remove_dir_all(&dir as &Path);
}

#[test]
fn isolated_worker_rejects_tampered_blob_tampered_cap_mask_and_bad_or_missing_key() {
    let key = [0x42u8; 32];
    let key_hex: String = key.iter().map(|b| format!("{b:02x}")).collect();
    let wrong_hex: String = [0x99u8; 32].iter().map(|b| format!("{b:02x}")).collect();
    let blob = minimal_valid_jit_blob();

    let valid_req = build_signed_ipc_req((0, 100_000, 65_536), "run", b"in", &blob, &key);
    let (st_ok, ok_flag, _) = spawn_raw_worker(&valid_req, Some(&key_hex));
    assert!(st_ok.success() && ok_flag == 1, "signed request must succeed");

    let mut tampered_blob_req = valid_req.clone();
    tampered_blob_req[32 + 3 + 2 + 40] ^= 0xff;
    let (st1, flag1, msg1) = spawn_raw_worker(&tampered_blob_req, Some(&key_hex));
    assert!(st1.success() && flag1 == 0);
    assert_eq!(msg1, "SandboxError: JIT provenance verification failed");

    let mut tampered_cap_req = valid_req.clone();
    tampered_cap_req[0] ^= 0x01;
    let (st2, flag2, msg2) = spawn_raw_worker(&tampered_cap_req, Some(&key_hex));
    assert!(st2.success() && flag2 == 0);
    assert_eq!(msg2, "SandboxError: JIT provenance verification failed");

    let (st3, flag3, msg3) = spawn_raw_worker(&valid_req, None);
    assert!(st3.success() && flag3 == 0);
    assert_eq!(msg3, "SandboxError: JIT provenance verification failed");

    let (st4, flag4, msg4) = spawn_raw_worker(&valid_req, Some(&wrong_hex));
    assert!(st4.success() && flag4 == 0);
    assert_eq!(msg4, "SandboxError: JIT provenance verification failed");

    let (st5, flag5, msg5) = spawn_raw_worker(&valid_req, Some("not_hex"));
    assert!(st5.success() && flag5 == 0);
    assert_eq!(msg5, "SandboxError: JIT provenance verification failed");
}
