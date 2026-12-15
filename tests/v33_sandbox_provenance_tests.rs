// SPDX-License-Identifier: Apache-2.0

use std::fs;
use std::io::{Read, Write};
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};

use helonium::codegen::jit::verify_and_map_hplug;
use helonium::rt::plugin_capsule::host_arch_id;
use helonium::rt::plugin_capsule_v3::{
    decode_and_verify_hplug_v3, encode_hplug_v3, CapsuleSlice, UniversalCapsule, ARCH_WASM32, OS_ANY,
};
use helonium::rt::plugin_os_worker::call_plugin_isolated;
use helonium::rt::plugin_rt::{get_plugin_blob, load_plugin};
use helonium::rt::plugin_sandbox::last_trap;

fn tmp_dir(tag: &str) -> PathBuf {
    let p = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("target/helo_v33_prov_tmp")
        .join(format!("{}_{}", tag, std::process::id()));
    let _ = fs::remove_dir_all(&p);
    fs::create_dir_all(&p).unwrap();
    p
}

fn minimal_wasm_bytes_with_jit_like_offsets() -> Vec<u8> {
    let mut wasm = vec![0u8; 64];
    wasm[0..8].copy_from_slice(b"\x00asm\x01\x00\x00\x00");
    wasm[24..32].copy_from_slice(&40u64.to_le_bytes());
    wasm
}

#[test]
fn verify_and_map_hplug_rejects_wasm32_only_v3_capsule() {
    let wasm = minimal_wasm_bytes_with_jit_like_offsets();
    let cap = UniversalCapsule {
        cap_mask: 0,
        abi_hash: [0x11; 32],
        pubkey: None,
        slices: vec![CapsuleSlice {
            kind: ARCH_WASM32,
            os_mask: OS_ANY,
            blake3: helonium::blake3::hash_bytes(&wasm),
            bytes: wasm,
        }],
    };
    let bytes = encode_hplug_v3(&cap, None);
    let err = verify_and_map_hplug(&bytes, Some(&[0x11; 32]))
        .err()
        .expect("wasm32-only v3 capsule must not map as native JIT");
    assert!(err.contains("no native JIT slice"), "unexpected err: {err}");
}

#[test]
fn wasm32_v3_plugin_cannot_be_exported_as_native_blob_or_isolated_jit() {
    let dir = tmp_dir("wasm_iso");
    let wasm = minimal_wasm_bytes_with_jit_like_offsets();
    let abi = [0x22u8; 32];
    let cap = UniversalCapsule {
        cap_mask: 0,
        abi_hash: abi,
        pubkey: None,
        slices: vec![CapsuleSlice {
            kind: ARCH_WASM32,
            os_mask: OS_ANY,
            blake3: helonium::blake3::hash_bytes(&wasm),
            bytes: wasm,
        }],
    };
    let hplug_path = dir.join("wasm_only.hplug");
    fs::write(&hplug_path, encode_hplug_v3(&cap, None)).unwrap();
    let abi_hex: String = abi.iter().map(|b| format!("{b:02x}")).collect();
    let handle = load_plugin(hplug_path.to_str().unwrap(), &abi_hex, 0).expect("load wasm v3");
    assert!(get_plugin_blob(handle).is_none(), "WasmVm must not expose native JIT blob");
    let ret = call_plugin_isolated(handle, "run", 0, 1000, 65536);
    assert_eq!(ret, 0);
    assert!(
        last_trap().contains("requires native JIT plugin"),
        "expected fail-closed trap, got: {}",
        last_trap()
    );
    let _ = fs::remove_dir_all(&dir as &Path);
}

#[test]
fn worker_rejects_wasm_magic_even_with_valid_jit_offsets_in_raw_ipc() {
    let wasm = minimal_wasm_bytes_with_jit_like_offsets();
    let key = [0x33u8; 32];
    let key_hex: String = key.iter().map(|b| format!("{b:02x}")).collect();
    let mut req = Vec::with_capacity(64 + wasm.len());
    req.extend_from_slice(&0u32.to_le_bytes());
    req.extend_from_slice(&1000i64.to_le_bytes());
    req.extend_from_slice(&65536i64.to_le_bytes());
    req.extend_from_slice(&0u32.to_le_bytes());
    req.extend_from_slice(&0u32.to_le_bytes());
    req.extend_from_slice(&(wasm.len() as u32).to_le_bytes());
    req.extend_from_slice(&wasm);
    let mac = helonium::rt::crypto::hmac_sha256(&key, &req);
    req.extend_from_slice(&mac);

    let mut child = Command::new(env!("CARGO_BIN_EXE_helo"))
        .env("HELO_SANDBOX_WORKER", "1")
        .env("HELO_SANDBOX_PROV_KEY", key_hex)
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .spawn()
        .expect("spawn sandbox worker");
    child.stdin.take().unwrap().write_all(&req).unwrap();
    let mut out = Vec::new();
    child.stdout.take().unwrap().read_to_end(&mut out).unwrap();
    let st = child.wait().unwrap();
    assert!(st.success());
    assert!(out.len() >= 5 && out[0] == 0);
    let len = u32::from_le_bytes(out[1..5].try_into().unwrap()) as usize;
    let msg = String::from_utf8_lossy(&out[5..5 + len]);
    assert!(msg.contains("WASM bytecode cannot be mapped as native JIT"), "got: {msg}");
}

#[test]
fn v3_capsule_rejects_excessive_slice_count_and_accepts_native_slice_mapping() {
    let mut empty = vec![0u8; 148];
    empty[0..8].copy_from_slice(b"HPLG\x03\x00\x00\x00");
    let err_zero = decode_and_verify_hplug_v3(&empty, None, None).expect_err("must reject 0 slices");
    assert!(err_zero.contains("no slices"), "got: {err_zero}");

    let mut bad = vec![0u8; 148];
    bad[0..8].copy_from_slice(b"HPLG\x03\x00\x00\x00");
    bad[44..48].copy_from_slice(&1025u32.to_le_bytes());
    let err = decode_and_verify_hplug_v3(&bad, None, None).expect_err("must reject > 1024 slices");
    assert!(err.contains("slice count exceeds limit"), "got: {err}");

    let mut native_blob = vec![0u8; 64];
    native_blob[24..32].copy_from_slice(&40u64.to_le_bytes());
    let cap = UniversalCapsule {
        cap_mask: 0,
        abi_hash: [0x33; 32],
        pubkey: None,
        slices: vec![CapsuleSlice {
            kind: host_arch_id(),
            os_mask: OS_ANY,
            blake3: helonium::blake3::hash_bytes(&native_blob),
            bytes: native_blob,
        }],
    };
    let bytes = encode_hplug_v3(&cap, None);
    assert!(verify_and_map_hplug(&bytes, Some(&[0x33; 32])).is_ok());
}
