// SPDX-License-Identifier: Apache-2.0

use helonium::blake3::hash_bytes;
use helonium::codegen::jit::{verify_and_map_hplug, JIT_GUARD_PAGE};
use helonium::codegen::x86_64::{compile_hosted_module as compile_x64, OsAbi};
use helonium::ir::{FuncId, Inst, IrFunc, IrModule, IrParamKind, IrSimdOp, VReg};
use helonium::rt::plugin_capsule::{encode_hplug_signed, host_arch_id, PluginCapsule};

fn wrap_jit_blob(code: &[u8]) -> Vec<u8> {
    let mut blob = vec![0u8; (40 + code.len()).max(64)];
    blob[24..32].copy_from_slice(&40u64.to_le_bytes());
    blob[40..40 + code.len()].copy_from_slice(code);
    blob
}

#[test]
fn jit_rejects_raw_hplg_zip_shebang_and_verifies_tail_trap_padding() {
    for prefix in [&b"HPLG\x03\x00\x00\x00"[..], b"PK\x03\x04\x14\x00\x00\x00", b"#!/bin/sh\n"] {
        let mut bad = vec![0u8; 64];
        bad[..prefix.len()].copy_from_slice(prefix);
        bad[24..32].copy_from_slice(&40u64.to_le_bytes());
        let cap = PluginCapsule { arch_id: host_arch_id(), cap_mask: 0, abi_hash: [0x51u8; 32], blob: bad };
        let signed = encode_hplug_signed(&cap, &[0x52u8; 32]);
        let err = verify_and_map_hplug(&signed, Some(&[0x51u8; 32]))
            .err()
            .expect("foreign/capsule header must not be mapped as raw JIT");
        assert!(err.contains("cannot be mapped as native JIT"), "got: {err}");
    }

    #[cfg(target_arch = "x86_64")]
    let code = &[0xb8, 7, 0, 0, 0, 0xc3][..];
    #[cfg(target_arch = "aarch64")]
    let code = &[0xe0, 0x00, 0x80, 0xd2, 0xc0, 0x03, 0x5f, 0xd6][..];
    #[cfg(not(any(target_arch = "x86_64", target_arch = "aarch64")))]
    let code = &[0u8; 8][..];

    let blob = wrap_jit_blob(code);
    let expected = hash_bytes(&blob);
    let cap = helonium::rt::plugin_capsule::PluginCapsule {
        arch_id: helonium::rt::plugin_capsule::host_arch_id(),
        cap_mask: 0,
        abi_hash: [0x51u8; 32],
        blob: blob.clone(),
    };
    let signed = helonium::rt::plugin_capsule::encode_hplug_signed(&cap, &[0x52u8; 32]);
    let mapped = verify_and_map_hplug(&signed, Some(&[0x51u8; 32])).expect("map verified hplug");
    assert!(mapped.verify_provenance(&expected));
    let (base, addr, end) = mapped.guard_layout();
    assert!(addr - base >= JIT_GUARD_PAGE && end - addr >= blob.len());
    #[cfg(any(target_arch = "x86_64", target_arch = "aarch64"))]
    assert_eq!(mapped.execute(), 7);
}

#[test]
fn win64_simd_insts_preserve_rsi_and_rdi_unlike_sysv() {
    let simd_fn = |op: IrSimdOp, argc: u32, has_dst: bool| {
        let args: Vec<VReg> = (0..argc).map(VReg).collect();
        let dst = has_dst.then_some(VReg(argc));
        let f = IrFunc {
            id: FuncId(0),
            name: "main".into(),
            is_main: true,
            param_count: argc,
            param_kinds: vec![IrParamKind::I64; argc as usize],
            vreg_count: argc + u32::from(has_dst),
            label_count: 0,
            local_stack_bytes: 0,
            src_file: "v51_win64.hl".into(),
            src_line: 1,
            insts: vec![
                Inst::SimdOp { op, dst, args },
                Inst::Ret { val: dst.or(Some(VReg(0))) },
            ],
        };
        IrModule { funcs: vec![f], main_func: Some(FuncId(0)), strings: vec![], uses_rt: false }
    };

    for (op, argc, has_dst, expect_push, expect_pop) in [
        (IrSimdOp::I8Dot, 4, true, &[0x56u8, 0x57][..], &[0x5f, 0x5e][..]),
        (IrSimdOp::I32HAdd, 2, true, &[0x56][..], &[0x5e][..]),
        (IrSimdOp::F32Fma, 5, false, &[0x56, 0x57][..], &[0x5f, 0x5e][..]),
    ] {
        let ir = simd_fn(op, argc, has_dst);
        let win = compile_x64(&ir, OsAbi::Windows);
        let lin = compile_x64(&ir, OsAbi::Linux);
        assert!(win.windows(expect_push.len()).any(|w| w == expect_push), "Win64 {op:?} missing push rsi/rdi");
        assert!(win.windows(expect_pop.len()).any(|w| w == expect_pop), "Win64 {op:?} missing pop rdi/rsi");
        assert_ne!(win, lin, "Win64 and SysV must differ when preserving RSI/RDI for {op:?}");
    }
}

#[cfg(all(target_os = "linux", target_arch = "x86_64"))]
mod linux_seccomp_v51 {
    use std::io::{Read, Write};
    use std::process::{Command, ExitStatus, Stdio};

    use helonium::rt::crypto::hmac_sha256;

    use super::wrap_jit_blob;

    fn spawn_worker(blob: &[u8]) -> (ExitStatus, Vec<u8>) {
        let key = [0x51u8; 32];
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

    fn x86_64_syscall6(nr: u32, a: [u64; 6]) -> Vec<u8> {
        let mut c = Vec::with_capacity(72);
        c.push(0xb8);
        c.extend_from_slice(&nr.to_le_bytes());
        for (pfx, val) in [
            (&[0x48, 0xbf][..], a[0]), (&[0x48, 0xbe][..], a[1]), (&[0x48, 0xba][..], a[2]),
            (&[0x49, 0xba][..], a[3]), (&[0x49, 0xb8][..], a[4]), (&[0x49, 0xb9][..], a[5]),
        ] {
            c.extend_from_slice(pfx);
            c.extend_from_slice(&val.to_le_bytes());
        }
        c.extend_from_slice(&[0x0f, 0x05, 0x31, 0xc0, 0xc3]);
        c
    }

    #[test]
    fn seccomp_filters_futex_pi_ops_and_mmap_offset_and_blocks_modern_escapes() {
        for safe_op in [0x81u64, 0x8a] {
            let blob = wrap_jit_blob(&x86_64_syscall6(202, [0, safe_op, 1, 0, 0, 0]));
            let (status, out) = spawn_worker(&blob);
            assert!(status.success(), "safe futex op={safe_op:#x} must be allowed");
            assert!(out.len() >= 5 && out[0] == 1);
        }
        for bad_op in [2u64, 6, 7, 8, 11, 12, 13, 0x86, 0x1_0000_0081] {
            let blob = wrap_jit_blob(&x86_64_syscall6(202, [0, bad_op, 0, 0, 0, 0]));
            let (status, out) = spawn_worker(&blob);
            assert!(!status.success(), "dangerous futex op={bad_op:#x} must be killed");
            assert!(out.is_empty());
        }

        let safe_mmap = wrap_jit_blob(&x86_64_syscall6(9, [0, 4096, 3, 0x22, u64::MAX, 0]));
        let (st_ok, out_ok) = spawn_worker(&safe_mmap);
        assert!(st_ok.success() && out_ok.len() >= 5 && out_ok[0] == 1);

        for (prot, flags, off) in [(7u64, 0x22u64, 0u64), (3, 0x21, 0), (3, 0x32, 0), (3, 0x22, 4096)] {
            let blob = wrap_jit_blob(&x86_64_syscall6(9, [0, 4096, prot, flags, u64::MAX, off]));
            let (status, out) = spawn_worker(&blob);
            assert!(!status.success(), "mmap prot={prot} flags={flags:#x} off={off} must be killed");
            assert!(out.is_empty());
        }

        for nr in [157u32, 158, 321, 425, 435, 447] {
            let blob = wrap_jit_blob(&x86_64_syscall6(nr, [0; 6]));
            let (status, out) = spawn_worker(&blob);
            assert!(!status.success(), "escape syscall {nr} must be killed");
            assert!(out.is_empty());
        }

        let nop_fallthrough = wrap_jit_blob(&[0x90u8; 24]);
        let (st_nop, out_nop) = spawn_worker(&nop_fallthrough);
        assert!(!st_nop.success() && out_nop.is_empty(), "JIT tail INT3 pad must trap fall-through");
    }
}
