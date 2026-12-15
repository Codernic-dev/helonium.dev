// SPDX-License-Identifier: Apache-2.0

use std::io::{Read, Write};
use std::process::{Command, ExitStatus, Stdio};

use helonium::blake3::hash_bytes;
use helonium::codegen::jit::verify_and_map_hplug;
use helonium::rt::crypto::hmac_sha256;
use helonium::rt::plugin_capsule::{
    decode_and_verify_hplug_trusted, encode_hplug_signed, host_arch_id, PluginCapsule,
};
use helonium::rt::plugin_capsule_v3::{
    decode_and_verify_hplug_v3, encode_hplug_v3, CapsuleSlice, UniversalCapsule, OS_ANY,
};

fn minimal_ret_blob() -> Vec<u8> {
    let mut blob = vec![0u8; 64];
    blob[24..32].copy_from_slice(&40u64.to_le_bytes());
    #[cfg(target_arch = "x86_64")]
    blob[40..43].copy_from_slice(&[0x31, 0xc0, 0xc3]);
    #[cfg(target_arch = "aarch64")]
    blob[40..48].copy_from_slice(&[0x00, 0x00, 0x80, 0xd2, 0xc0, 0x03, 0x5f, 0xd6]);
    blob
}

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

fn spawn_worker(req: &[u8], key_hex: &str) -> (ExitStatus, Vec<u8>) {
    let mut cmd = Command::new(env!("CARGO_BIN_EXE_helo"));
    cmd.env_clear()
        .env("HELO_SANDBOX_WORKER", "1")
        .env("HELO_SANDBOX_PROV_KEY", key_hex)
        .env("HELO_SANDBOX_IPC_FD", "2")
        .stdin(Stdio::piped())
        .stdout(Stdio::null())
        .stderr(Stdio::piped());
    let mut child = cmd.spawn().expect("spawn sandbox worker");
    child.stdin.take().unwrap().write_all(req).unwrap();
    let mut out = Vec::new();
    child.stderr.take().unwrap().read_to_end(&mut out).unwrap();
    let status = child.wait().unwrap();
    (status, out)
}

#[test]
fn jit_provenance_hash_and_foreign_binary_rejection() {
    let blob = minimal_ret_blob();
    let expected_hash = hash_bytes(&blob);
    let cap = PluginCapsule {
        arch_id: host_arch_id(),
        cap_mask: 0,
        abi_hash: [0x11u8; 32],
        blob: blob.clone(),
    };
    let seed = [0x22u8; 32];
    let bytes = encode_hplug_signed(&cap, &seed);
    let mapped = verify_and_map_hplug(&bytes, Some(&[0x11u8; 32])).expect("map signed hplug");
    assert!(mapped.verify_provenance(&expected_hash));
    assert!(!mapped.verify_provenance(&[0xffu8; 32]));
    let (lo, mid, hi) = mapped.guard_layout();
    assert!(lo < mid && mid < hi);

    for magic in [&b"\0asm\x01\x00\x00\x00"[..], b"\x7fELF\x02\x01\x01\x00", b"MZ\x90\x00\x03\x00\x00\x00", b"\xcf\xfa\xed\xfe\x07\x00\x00\x01"] {
        let mut foreign = vec![0u8; 64];
        foreign[..magic.len()].copy_from_slice(magic);
        foreign[24..32].copy_from_slice(&40u64.to_le_bytes());
        let bad_cap = PluginCapsule {
            arch_id: host_arch_id(),
            cap_mask: 0,
            abi_hash: [0x11u8; 32],
            blob: foreign,
        };
        let bad_bytes = encode_hplug_signed(&bad_cap, &seed);
        let err = verify_and_map_hplug(&bad_bytes, Some(&[0x11u8; 32]))
            .err()
            .expect("foreign binary must be rejected");
        assert!(err.contains("cannot be mapped as native JIT"), "unexpected error: {err}");
    }
}

#[test]
fn capsule_v2_and_v3_provenance_and_tamper_checks() {
    let blob = minimal_ret_blob();
    let seed = [0x33u8; 32];
    let (pk, _) = helonium::rt::crypto::ed25519::keypair_from_seed(&seed);
    let cap_v2 = PluginCapsule {
        arch_id: host_arch_id(),
        cap_mask: 0,
        abi_hash: [0x44u8; 32],
        blob: blob.clone(),
    };
    let v2_bytes = encode_hplug_signed(&cap_v2, &seed);
    assert!(decode_and_verify_hplug_trusted(&v2_bytes, Some(&[0x44u8; 32]), Some(&pk)).is_ok());
    assert!(decode_and_verify_hplug_trusted(&v2_bytes, Some(&[0x44u8; 32]), Some(&[0x99u8; 32])).is_err());

    let slice = CapsuleSlice {
        kind: host_arch_id(),
        os_mask: OS_ANY,
        blake3: hash_bytes(&blob),
        bytes: blob,
    };
    let cap_v3 = UniversalCapsule {
        cap_mask: 0,
        abi_hash: [0x55u8; 32],
        slices: vec![slice],
        pubkey: Some(pk),
    };
    let mut v3_bytes = encode_hplug_v3(&cap_v3, Some(&seed));
    assert!(decode_and_verify_hplug_v3(&v3_bytes, Some(&[0x55u8; 32]), Some(&pk)).is_ok());
    assert!(decode_and_verify_hplug_v3(&v3_bytes, Some(&[0x55u8; 32]), Some(&[0x99u8; 32])).is_err());
    let last = v3_bytes.len() - 1;
    v3_bytes[last] ^= 0xff;
    let err = decode_and_verify_hplug_v3(&v3_bytes, Some(&[0x55u8; 32]), Some(&pk)).unwrap_err();
    assert!(err.contains("BLAKE3 integrity mismatch"), "got: {err}");
}

#[cfg(all(target_os = "linux", target_arch = "x86_64"))]
#[test]
fn linux_seccomp_kills_ptrace_wx_memfd_and_process_vm_syscalls() {
    let key = [0x66u8; 32];
    let key_hex: String = key.iter().map(|b| format!("{b:02x}")).collect();
    let blocked = [10u32, 56, 57, 58, 101, 157, 310, 311, 319, 322, 323];
    for nr in blocked {
        let b = nr.to_le_bytes();
        let code = [0xb8, b[0], b[1], b[2], b[3], 0x0f, 0x05, 0x31, 0xc0, 0xc3];
        let mut blob = vec![0u8; 64];
        blob[24..32].copy_from_slice(&40u64.to_le_bytes());
        blob[40..40 + code.len()].copy_from_slice(&code);
        let req = signed_ipc_req((0, 100_000, 65_536), "", &[], &blob, &key);
        let (status, out) = spawn_worker(&req, &key_hex);
        assert!(!status.success(), "syscall {nr} must be killed by seccomp");
        assert!(out.is_empty(), "killed syscall {nr} must not emit reply");
    }

    // Also verify mmap(PROT_READ|PROT_WRITE|PROT_EXEC=7, MAP_PRIVATE|MAP_ANON=0x22) is killed.
    // mov eax, 9; xor edi, edi; mov esi, 4096; mov edx, 7; mov r10d, 0x22; syscall; xor eax, eax; ret
    let mmap_rwx = [
        0xb8, 0x09, 0x00, 0x00, 0x00,
        0x31, 0xff,
        0xbe, 0x00, 0x10, 0x00, 0x00,
        0xba, 0x07, 0x00, 0x00, 0x00,
        0x41, 0xba, 0x22, 0x00, 0x00, 0x00,
        0x0f, 0x05,
        0x31, 0xc0, 0xc3,
    ];
    let mut blob = vec![0u8; 80];
    blob[24..32].copy_from_slice(&40u64.to_le_bytes());
    blob[40..40 + mmap_rwx.len()].copy_from_slice(&mmap_rwx);
    let req = signed_ipc_req((0, 100_000, 65_536), "", &[], &blob, &key);
    let (status, out) = spawn_worker(&req, &key_hex);
    assert!(!status.success(), "mmap(PROT_EXEC) must be killed by seccomp");
    assert!(out.is_empty(), "killed mmap(PROT_EXEC) must not emit reply");
}
