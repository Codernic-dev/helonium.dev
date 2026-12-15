// SPDX-License-Identifier: Apache-2.0

#[cfg(all(target_os = "linux", target_arch = "x86_64"))]
mod linux_wx_sandbox {
    use std::io::{Read, Write};
    use std::process::{Command, ExitStatus, Stdio};

    fn spawn_worker_with_blob(blob: &[u8]) -> (ExitStatus, Vec<u8>) {
        let key = [0x5au8; 32];
        let key_hex: String = key.iter().map(|b| format!("{b:02x}")).collect();
        let mut req = Vec::with_capacity(64 + blob.len());
        req.extend_from_slice(&0u32.to_le_bytes());
        req.extend_from_slice(&100_000i64.to_le_bytes());
        req.extend_from_slice(&65_536i64.to_le_bytes());
        req.extend_from_slice(&0u32.to_le_bytes());
        req.extend_from_slice(&0u32.to_le_bytes());
        req.extend_from_slice(&(blob.len() as u32).to_le_bytes());
        req.extend_from_slice(blob);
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
        let status = child.wait().unwrap();
        (status, out)
    }

    fn wrap_jit_blob(code: &[u8]) -> Vec<u8> {
        let total = (40 + code.len()).max(64);
        let mut blob = vec![0u8; total];
        blob[24..32].copy_from_slice(&40u64.to_le_bytes());
        blob[40..40 + code.len()].copy_from_slice(code);
        blob
    }

    fn x86_64_mmap_code_u64(prot: u64, flags: u64) -> Vec<u8> {
        let pb = prot.to_le_bytes();
        let fb = flags.to_le_bytes();
        let mut c = Vec::with_capacity(56);
        c.extend_from_slice(&[0xb8, 9, 0, 0, 0]);
        c.extend_from_slice(&[0x31, 0xff]);
        c.extend_from_slice(&[0xbe, 0x00, 0x10, 0x00, 0x00]);
        c.extend_from_slice(&[0x48, 0xba, pb[0], pb[1], pb[2], pb[3], pb[4], pb[5], pb[6], pb[7]]);
        c.extend_from_slice(&[0x49, 0xba, fb[0], fb[1], fb[2], fb[3], fb[4], fb[5], fb[6], fb[7]]);
        c.extend_from_slice(&[0x41, 0xb8, 0xff, 0xff, 0xff, 0xff]);
        c.extend_from_slice(&[0x45, 0x31, 0xc9]);
        c.extend_from_slice(&[0x0f, 0x05]);
        c.extend_from_slice(&[0x31, 0xc0, 0xc3]);
        c
    }

    fn x86_64_syscall_nr_code(nr: u32) -> Vec<u8> {
        let b = nr.to_le_bytes();
        vec![0xb8, b[0], b[1], b[2], b[3], 0x0f, 0x05, 0x31, 0xc0, 0xc3]
    }

    #[test]
    fn isolated_worker_enforces_wx_on_mmap_and_allows_rw_mmap() {
        let rw_blob = wrap_jit_blob(&x86_64_mmap_code_u64(0x03, 0x22));
        let (rw_status, rw_out) = spawn_worker_with_blob(&rw_blob);
        assert!(rw_status.success(), "RW anonymous mmap must succeed");
        assert!(rw_out.len() >= 5 && rw_out[0] == 1, "expected ok reply for RW mmap");

        for (label, prot, flags) in [
            ("PROT_EXEC", 0x07u64, 0x22u64),
            ("MAP_FIXED", 0x03, 0x32),
            ("MAP_EXECUTABLE", 0x03, 0x1022),
            ("MAP_HUGETLB", 0x03, 0x40022),
            ("MAP_DROPPABLE", 0x03, 0x2a),
            ("MAP_FIXED_NOREPLACE", 0x03, 0x10_0022),
            ("exotic prot", 0x0b, 0x22),
            ("high-32 prot", 0x1_0000_0003, 0x22),
            ("high-32 flags", 0x03, 0x1_0000_0022),
        ] {
            let blob = wrap_jit_blob(&x86_64_mmap_code_u64(prot, flags));
            let (status, out) = spawn_worker_with_blob(&blob);
            assert!(!status.success(), "{label} mmap must be killed by sandbox");
            assert!(out.is_empty(), "killed {label} worker must not emit reply");
        }
    }

    #[test]
    fn isolated_worker_kills_mprotect_and_dangerous_syscalls() {
        let blocked_nrs = [
            10u32, 25, 30, 41, 42, 56, 57, 58, 59, 101, 157, 165, 246, 257, 298, 310, 311, 319, 320,
            321, 322, 323, 329, 425, 426, 427, 434, 435, 437, 444, 447,
        ];
        for nr in blocked_nrs {
            let blob = wrap_jit_blob(&x86_64_syscall_nr_code(nr));
            let (status, out) = spawn_worker_with_blob(&blob);
            assert!(!status.success(), "syscall {nr} must be killed fail-closed");
            assert!(out.is_empty(), "syscall {nr} must not return a reply");
        }
    }
}

use helonium::codegen::jit::verify_and_map_hplug;
use helonium::rt::plugin_capsule::host_arch_id;
use helonium::rt::plugin_capsule_v3::{
    decode_and_verify_hplug_v3, encode_hplug_v3, CapsuleSlice, UniversalCapsule, OS_ANY,
};

#[test]
fn v3_capsule_rejects_tampered_native_slice_and_untrusted_signer() {
    let mut native_blob = vec![0u8; 64];
    native_blob[24..32].copy_from_slice(&40u64.to_le_bytes());
    let seed = [0x42u8; 32];
    let cap = UniversalCapsule {
        cap_mask: 0,
        abi_hash: [0x55; 32],
        pubkey: None,
        slices: vec![CapsuleSlice {
            kind: host_arch_id(),
            os_mask: OS_ANY,
            blake3: helonium::blake3::hash_bytes(&native_blob),
            bytes: native_blob,
        }],
    };
    let signed = encode_hplug_v3(&cap, Some(&seed));
    assert!(verify_and_map_hplug(&signed, Some(&[0x55; 32])).is_ok());

    let wrong_pk = [0x99u8; 32];
    let err_pk = decode_and_verify_hplug_v3(&signed, Some(&[0x55; 32]), Some(&wrong_pk))
        .expect_err("wrong trusted pubkey must fail");
    assert!(err_pk.contains("not trusted"), "got: {err_pk}");

    let mut tampered = signed.clone();
    let last = tampered.len() - 1;
    tampered[last] ^= 0xff;
    assert!(verify_and_map_hplug(&tampered, Some(&[0x55; 32])).is_err());

    let mut forged = signed;
    forged[48] = 1;
    let mut id_pt = [0u8; 32];
    id_pt[0] = 1;
    forged[52..84].copy_from_slice(&id_pt);
    forged[84..116].copy_from_slice(&id_pt);
    forged[116..148].fill(0);
    assert!(decode_and_verify_hplug_v3(&forged, Some(&[0x55; 32]), None).is_err());
    forged[52..84].fill(0);
    forged[84..116].fill(0);
    assert!(decode_and_verify_hplug_v3(&forged, Some(&[0x55; 32]), None).is_err());
}
