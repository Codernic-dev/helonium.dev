// SPDX-License-Identifier: Apache-2.0

use helonium::codegen::jit::{verify_and_map_hplug, JIT_GUARD_PAGE};
use helonium::rt::plugin_capsule::host_arch_id;
use helonium::rt::plugin_capsule_v3::{encode_hplug_v3, CapsuleSlice, UniversalCapsule, OS_ANY};

fn wrap_jit_blob(code: &[u8]) -> Vec<u8> {
    let mut blob = vec![0u8; (40 + code.len()).max(64)];
    blob[24..32].copy_from_slice(&40u64.to_le_bytes());
    blob[40..40 + code.len()].copy_from_slice(code);
    blob
}

fn minimal_ret42_code() -> &'static [u8] {
    #[cfg(target_arch = "x86_64")]
    { &[0xb8, 42, 0, 0, 0, 0xc3] }
    #[cfg(target_arch = "aarch64")]
    { &[0x40, 0x05, 0x80, 0xd2, 0xc0, 0x03, 0x5f, 0xd6] }
    #[cfg(not(any(target_arch = "x86_64", target_arch = "aarch64")))]
    { &[0u8; 8] }
}

#[test]
fn mapped_jit_module_enforces_wx_guard_pages_and_provenance() {
    let blob = wrap_jit_blob(minimal_ret42_code());
    let expected_hash = helonium::blake3::hash_bytes(&blob);
    let abi = [0x49u8; 32];
    let cap = UniversalCapsule {
        cap_mask: 0,
        abi_hash: abi,
        pubkey: None,
        slices: vec![CapsuleSlice {
            kind: host_arch_id(),
            os_mask: OS_ANY,
            blake3: expected_hash,
            bytes: blob.clone(),
        }],
    };
    let signed = encode_hplug_v3(&cap, Some(&[0x77u8; 32]));
    let mapped = verify_and_map_hplug(&signed, Some(&abi)).expect("verify_and_map_hplug");
    assert_eq!(mapped.provenance_hash(), expected_hash);
    let (base, addr, end) = mapped.guard_layout();
    assert!(addr - base >= JIT_GUARD_PAGE);
    assert!(end - addr >= blob.len());
    #[cfg(any(target_arch = "x86_64", target_arch = "aarch64"))]
    assert_eq!(mapped.execute(), 42);
    #[cfg(target_os = "linux")]
    verify_linux_proc_maps_wx(base, addr, end);
}

#[cfg(target_os = "linux")]
fn verify_linux_proc_maps_wx(base: usize, addr: usize, end: usize) {
    let maps = std::fs::read_to_string("/proc/self/maps").expect("read /proc/self/maps");
    let mut saw_rx = false;
    let mut saw_pre_guard = false;
    let mut saw_post_guard = false;
    for line in maps.lines() {
        let mut parts = line.split_whitespace();
        let Some(range) = parts.next() else { continue; };
        let Some(perms) = parts.next() else { continue; };
        let Some((lo_s, hi_s)) = range.split_once('-') else { continue; };
        let (Ok(lo), Ok(hi)) = (usize::from_str_radix(lo_s, 16), usize::from_str_radix(hi_s, 16)) else {
            continue;
        };
        if lo <= base && hi >= addr && lo < addr {
            assert_eq!(perms, "---p", "leading guard page must be PROT_NONE: {line}");
            saw_pre_guard = true;
        }
        if lo <= addr && hi >= end {
            assert_eq!(perms, "r-xp", "JIT code page must be strict R-X (W^X): {line}");
            saw_rx = true;
        }
        if lo <= end && hi > end {
            assert_eq!(perms, "---p", "trailing guard page must be PROT_NONE: {line}");
            saw_post_guard = true;
        }
    }
    assert!(saw_pre_guard && saw_rx && saw_post_guard, "missing JIT W^X/guard mapping in /proc/self/maps");
}

#[cfg(all(target_os = "linux", target_arch = "x86_64"))]
mod linux_seccomp_v49 {
    use std::io::{Read, Write};
    use std::process::{Command, ExitStatus, Stdio};

    use helonium::rt::crypto::hmac_sha256;

    use super::wrap_jit_blob;

    fn spawn_worker(blob: &[u8]) -> (ExitStatus, Vec<u8>) {
        let key = [0x91u8; 32];
        let key_hex: String = key.iter().map(|b| format!("{b:02x}")).collect();
        let mut req = Vec::with_capacity(64 + blob.len());
        req.extend_from_slice(&0u32.to_le_bytes());
        req.extend_from_slice(&100_000i64.to_le_bytes());
        req.extend_from_slice(&65_536i64.to_le_bytes());
        req.extend_from_slice(&0u32.to_le_bytes());
        req.extend_from_slice(&0u32.to_le_bytes());
        req.extend_from_slice(&(blob.len() as u32).to_le_bytes());
        req.extend_from_slice(blob);
        req.extend_from_slice(&hmac_sha256(&key, &req));

        let mut child = Command::new(env!("CARGO_BIN_EXE_helo"))
            .env_clear()
            .env("HELO_SANDBOX_WORKER", "1")
            .env("HELO_SANDBOX_IPC_FD", "2")
            .env("HELO_SANDBOX_PROV_KEY", key_hex)
            .stdin(Stdio::piped())
            .stdout(Stdio::null())
            .stderr(Stdio::piped())
            .spawn()
            .expect("spawn sandbox worker");
        child.stdin.take().unwrap().write_all(&req).unwrap();
        let mut out = Vec::new();
        child.stderr.take().unwrap().read_to_end(&mut out).unwrap();
        (child.wait().unwrap(), out)
    }

    fn x86_64_syscall3(nr: u32, a0: u64, a1: u64, a2: u64) -> Vec<u8> {
        let b = nr.to_le_bytes();
        let mut c = Vec::with_capacity(40);
        c.extend_from_slice(&[0xb8, b[0], b[1], b[2], b[3]]);
        c.extend_from_slice(&[0x48, 0xbf]);
        c.extend_from_slice(&a0.to_le_bytes());
        c.extend_from_slice(&[0x48, 0xbe]);
        c.extend_from_slice(&a1.to_le_bytes());
        c.extend_from_slice(&[0x48, 0xba]);
        c.extend_from_slice(&a2.to_le_bytes());
        c.extend_from_slice(&[0x0f, 0x05, 0x31, 0xc0, 0xc3]);
        c
    }

    #[test]
    fn linux_seccomp_filters_madvise_advice_args() {
        for advice in [0u64, 1, 2, 3, 4, 8] {
            let blob = wrap_jit_blob(&x86_64_syscall3(28, 0, 4096, advice));
            let (status, out) = spawn_worker(&blob);
            assert!(status.success(), "safe madvise advice={advice} must be allowed");
            assert!(out.len() >= 5 && out[0] == 1);
        }
        for advice in [5u64, 9, 12, 14, 23, 100, 102, 0x1_0000_0004] {
            let blob = wrap_jit_blob(&x86_64_syscall3(28, 0, 4096, advice));
            let (status, out) = spawn_worker(&blob);
            assert!(!status.success(), "unsafe madvise advice={advice:#x} must be killed");
            assert!(out.is_empty());
        }
    }

    #[test]
    fn linux_seccomp_restricts_fd_syscalls_and_blocks_ptrace_vm() {
        for (nr, fd) in [(1u32, 1u64), (1, 2), (5, 0), (20, 1)] {
            let blob = wrap_jit_blob(&x86_64_syscall3(nr, fd, 0, 0));
            let (status, out) = spawn_worker(&blob);
            assert!(status.success(), "syscall {nr} on stdio fd {fd} must be allowed");
            assert!(out.len() >= 5 && out[0] == 1);
        }
        for (nr, fd) in [
            (0u32, 3u64), (1, 3), (5, 3), (20, 3), (0, 70), (1, 0x1_0000_0001),
            (101, 0), (310, 0), (311, 0), (329, 0),
        ] {
            let blob = wrap_jit_blob(&x86_64_syscall3(nr, fd, 0, 0));
            let (status, out) = spawn_worker(&blob);
            assert!(!status.success(), "syscall {nr} fd={fd:#x} must be killed by seccomp");
            assert!(out.is_empty());
        }
    }
}
