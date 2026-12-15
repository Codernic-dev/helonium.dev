// SPDX-License-Identifier: Apache-2.0

use std::fs;
use std::path::{Path, PathBuf};

use helonium::coc::{CAP_FFI, CAP_GPU, CAP_NET};
use helonium::rt::ops::RtOp;
use helonium::rt::ops_caps::is_op_allowed_by_mask;
use helonium::rt::plugin_sandbox::{PluginTrap, SandboxGuard};
use helonium::{build_plugin_capsule_signed, run_project_jit};

fn host_tmp(tag: &str) -> PathBuf {
    let p = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("target/helo_v29_hostile_tmp").join(format!("{}_{}", tag, std::process::id()));
    let _ = fs::remove_dir_all(&p);
    fs::create_dir_all(p.join("src/ports")).unwrap();
    fs::create_dir_all(p.join("src/adapters")).unwrap();
    fs::write(p.join("codernic-manifest.json"), r#"{"schema":"https://codernic.dev/schemas/manifest-v2.json","name":"v29_sec","version":"2.1.0","package_type":"application"}"#).unwrap();
    fs::write(p.join("src/ports/t.hl"), "pub port Tool { fn f(&self, x: i64) -> i64; }\n").unwrap();
    fs::write(p.join("src/adapters/t.hl"), "use ports::t::Tool;\npub struct D {}\nimpl Tool for D { pub fn f(&self, x: i64) -> i64 { x } }\n").unwrap();
    p
}

#[test]
fn ops_caps_is_default_deny_and_blocks_ffi_in_pure_sandbox() {
    assert!(is_op_allowed_by_mask(RtOp::StrConcat as u32, 0));
    assert!(is_op_allowed_by_mask(RtOp::BytesBlake3 as u32, 0));
    assert!(!is_op_allowed_by_mask(RtOp::HttpSsePipePost as u32, 0));
    assert!(is_op_allowed_by_mask(RtOp::HttpSsePipePost as u32, CAP_NET));
    assert!(!is_op_allowed_by_mask(RtOp::SimdGpuAllocF32 as u32, 0));
    assert!(is_op_allowed_by_mask(RtOp::SimdGpuAllocF32 as u32, CAP_GPU));
    assert!(!is_op_allowed_by_mask(RtOp::ExternCCall as u32, 0));
    assert!(is_op_allowed_by_mask(RtOp::ExternCCall as u32, CAP_FFI));
    assert!(!is_op_allowed_by_mask(9999, 0));
    assert!(!is_op_allowed_by_mask(9999, CAP_NET | CAP_FFI));
    let guard = SandboxGuard::enter(0, 1000, 65536, "ffi_test".into(), 0, 0, 0);
    assert_eq!(helonium::rt::dispatch_op(RtOp::ExternCCall as u64, 0, 0), 0);
    assert_eq!(guard.finish().trapped, Some(PluginTrap::CapDenied(RtOp::ExternCCall as u32)));
}

#[test]
fn isolated_worker_seccomp_rlimit_as_kills_oom_and_hang_plugins() {
    std::env::set_var("HELO_SANDBOX_WORKER_BIN", env!("CARGO_BIN_EXE_helo"));
    let dir: PathBuf = host_tmp("worker_hostile");
    let oom_hl = dir.join("oom.hl");
    let hang_hl = dir.join("hang.hl");
    fs::write(&oom_hl, "#[capabilities(pure)]\nfn main() -> i64 { let mut b = Bytes::with_capacity(262144); let mut i = 0; while i < 262144 { b.push(1); i += 1; } plugin::ret_bytes(b); 0 }\n").unwrap();
    fs::write(&hang_hl, "#[capabilities(pure)]\nfn main() -> i64 { while true {} 0 }\n").unwrap();
    let main_src = format!(
        "use adapters::t::D;\nuse ports::t::Tool;\nfn main() {{\n    let _d = D {{}};\n    let inp = Bytes::new();\n    let po = Plugin::<Tool>::load(\"{}\");\n    assert_eq(po.call_isolated(\"oom\", &inp, 1000000, 4096).len(), 0);\n    if !po.last_trap().contains(\"OutOfMemory\") {{ println(\"OOM_TRAP=\" + po.last_trap()); }}\n    assert_eq(po.last_trap().contains(\"OutOfMemory\"), true);\n    let ph = Plugin::<Tool>::load(\"{}\");\n    assert_eq(ph.call_isolated(\"hang\", &inp, 1000, 65536).len(), 0);\n    if !ph.last_trap().contains(\"OutOfFuel\") && !ph.last_trap().contains(\"Killed\") {{ println(\"HANG_TRAP=\" + ph.last_trap()); }}\n    assert_eq(ph.last_trap().contains(\"OutOfFuel\") || ph.last_trap().contains(\"Killed\"), true);\n}}\n",
        dir.join("oom.hplug").to_string_lossy().replace('\\', "/"), dir.join("hang.hplug").to_string_lossy().replace('\\', "/")
    );
    fs::write(dir.join("src/main.hl"), main_src).unwrap();
    fs::write(dir.join("oom.hplug"), build_plugin_capsule_signed(&oom_hl, Some(&dir), Some("Tool"), None).unwrap().0).unwrap();
    fs::write(dir.join("hang.hplug"), build_plugin_capsule_signed(&hang_hl, Some(&dir), Some("Tool"), None).unwrap().0).unwrap();
    let res = run_project_jit(&dir, vec![]).expect("isolated test run");
    assert_eq!(res.1, 0);
    let _ = fs::remove_dir_all(&dir as &Path);
}

#[test]
fn isolated_worker_rejects_oversized_stdin_header_without_oom() {
    use std::io::{Read, Write};
    use std::process::{Command, Stdio};
    let mut child = Command::new(env!("CARGO_BIN_EXE_helo")).env("HELO_SANDBOX_WORKER", "1")
        .stdin(Stdio::piped()).stdout(Stdio::piped()).spawn().expect("spawn sandbox worker");
    let mut hdr = Vec::with_capacity(32);
    for v in [0u32.to_le_bytes().as_slice(), &1000i64.to_le_bytes(), &65536i64.to_le_bytes(), &4u32.to_le_bytes(), &0u32.to_le_bytes(), &(512u32 * 1024 * 1024).to_le_bytes()] {
        hdr.extend_from_slice(v);
    }
    child.stdin.take().unwrap().write_all(&hdr).unwrap();
    let mut out = Vec::new();
    child.stdout.take().unwrap().read_to_end(&mut out).unwrap();
    let st = child.wait().unwrap();
    assert!(st.success());
    assert!(out.len() >= 5 && out[0] == 0);
    let len = u32::from_le_bytes(out[1..5].try_into().unwrap()) as usize;
    let msg = String::from_utf8_lossy(&out[5..5 + len]);
    assert!(msg.contains("request exceeds limit"), "unexpected reply: {msg}");
}

#[test]
fn isolated_worker_clears_parent_env_vars() {
    std::env::set_var("HELO_SANDBOX_WORKER_BIN", env!("CARGO_BIN_EXE_helo"));
    std::env::set_var("HELO_TEST_SECRET_ENV", "super_secret_parent_token");
    let dir = host_tmp("worker_env_clear");
    let env_dir = dir.join("env_pkg");
    fs::create_dir_all(env_dir.join("src")).unwrap();
    fs::write(env_dir.join("codernic-manifest.json"), r#"{"schema":"https://codernic.dev/schemas/manifest-v2.json","name":"envp","version":"0.1.0","package_type":"application","capabilities":["sys"]}"#).unwrap();
    fs::write(
        env_dir.join("src/main.hl"),
        "#[capabilities(sys)]\nfn main() -> i64 {\n    let v = cli::env_or(\"HELO_TEST_SECRET_ENV\", \"CLEARED\");\n    plugin::ret_bytes(Bytes::from_str(v));\n    0\n}\n",
    ).unwrap();
    let main_src = format!(
        "use adapters::t::D;\nuse ports::t::Tool;\nfn main() {{\n    let _d = D {{}};\n    let inp = Bytes::new();\n    let p = Plugin::<Tool>::load(\"{}\");\n    let out = p.call_isolated(\"probe\", &inp, 100000, 65536);\n    if out.to_utf8() != \"CLEARED\" {{ println(\"ENV_TRAP=\" + p.last_trap()); }}\n    assert_eq(out.to_utf8(), \"CLEARED\");\n}}\n",
        dir.join("env_probe.hplug").to_string_lossy().replace('\\', "/")
    );
    fs::write(dir.join("src/main.hl"), main_src).unwrap();
    fs::write(dir.join("env_probe.hplug"), build_plugin_capsule_signed(&env_dir, Some(&dir), Some("Tool"), None).unwrap().0).unwrap();
    let res = run_project_jit(&dir, vec![]).expect("isolated env probe run");
    assert_eq!(res.1, 0);
    std::env::remove_var("HELO_TEST_SECRET_ENV");
    let _ = fs::remove_dir_all(&dir as &Path);
}

#[test]
fn trap_jmp_unwinds_guest_exit_and_returns_sentinel() {
    extern "C" fn trapped_guest() -> i64 {
        helonium::rt::trap_jmp::trap_longjmp();
        42
    }
    let guard = SandboxGuard::enter(0, 1000, 65536, "trap_jmp_test".into(), 0, 0, 0);
    let entry: extern "C" fn() -> i64 = trapped_guest;
    let rc = helonium::rt::trap_jmp::call_jit_fn0_trapped(entry as usize);
    let _ = guard.finish();
    assert_eq!(rc, i32::MIN);
}

#[test]
fn mapped_jit_module_rejects_header_entry_and_oob_offsets() {
    use helonium::codegen::jit::MappedJitModule;
    assert!(unsafe { MappedJitModule::map_blob(&[0u8; 39]) }.is_err());
    assert!(unsafe { MappedJitModule::map_blob(&[0u8; 40]) }.is_err());
    for bad_off in [0u64, 16, 24, 31, 32, 36, 39, 64, 1024] {
        let mut blob = vec![0u8; 64];
        blob[24..32].copy_from_slice(&bad_off.to_le_bytes());
        assert!(unsafe { MappedJitModule::map_blob(&blob) }.is_err(), "entry_off={bad_off}");
    }
    for bad_tramp in [1u64, 16, 24, 32, 39, 64, 1024] {
        let mut blob = vec![0u8; 64];
        blob[24..32].copy_from_slice(&40u64.to_le_bytes());
        blob[32..40].copy_from_slice(&bad_tramp.to_le_bytes());
        assert!(unsafe { MappedJitModule::map_blob(&blob) }.is_err(), "tramp_off={bad_tramp}");
    }
    #[cfg(target_arch = "aarch64")]
    for unaligned in [41u64, 42, 43] {
        let mut b1 = vec![0u8; 64];
        b1[24..32].copy_from_slice(&unaligned.to_le_bytes());
        assert!(unsafe { MappedJitModule::map_blob(&b1) }.is_err());
        let mut b2 = vec![0u8; 64];
        b2[24..32].copy_from_slice(&40u64.to_le_bytes());
        b2[32..40].copy_from_slice(&unaligned.to_le_bytes());
        assert!(unsafe { MappedJitModule::map_blob(&b2) }.is_err());
    }
    let mut ok_blob = vec![0u8; 64];
    ok_blob[24..32].copy_from_slice(&40u64.to_le_bytes());
    assert!(unsafe { MappedJitModule::map_blob(&ok_blob) }.is_ok());
    ok_blob[32..40].copy_from_slice(&48u64.to_le_bytes());
    assert!(unsafe { MappedJitModule::map_blob(&ok_blob) }.is_ok());
}

#[cfg(target_os = "linux")]
#[test]
fn isolated_worker_seccomp_blocks_forbidden_syscalls() {
    std::env::set_var("HELO_SANDBOX_WORKER_BIN", env!("CARGO_BIN_EXE_helo"));
    let dir = host_tmp("worker_seccomp_block");
    let fs_dir = dir.join("fs_pkg");
    fs::create_dir_all(fs_dir.join("src")).unwrap();
    fs::write(fs_dir.join("codernic-manifest.json"), r#"{"schema":"https://codernic.dev/schemas/manifest-v2.json","name":"fsp","version":"0.1.0","package_type":"application","capabilities":["fs"]}"#).unwrap();
    fs::write(fs_dir.join("src/main.hl"), "#[capabilities(fs)]\nfn main() -> i64 {\n    let _ = fs::exists(\"/etc/passwd\");\n    0\n}\n").unwrap();
    let p = dir.join("seccomp_probe.hplug").to_string_lossy().replace('\\', "/");
    let main_src = format!("use adapters::t::D;\nuse ports::t::Tool;\nfn main() {{\n    let _d = D {{}};\n    let inp = Bytes::new();\n    let p = Plugin::<Tool>::load(\"{p}\");\n    let out = p.call_isolated(\"probe\", &inp, 100000, 65536);\n    assert_eq(out.len(), 0);\n    assert_eq(p.last_trap().contains(\"Killed\") || p.last_trap().len() > 0, true);\n}}\n");
    fs::write(dir.join("src/main.hl"), main_src).unwrap();
    fs::write(dir.join("seccomp_probe.hplug"), build_plugin_capsule_signed(&fs_dir, Some(&dir), Some("Tool"), None).unwrap().0).unwrap();
    let res = run_project_jit(&dir, vec![]).expect("isolated seccomp probe run");
    assert_eq!(res.1, 0);
    let _ = fs::remove_dir_all(&dir as &Path);
}

#[test]
fn capsule_rejects_malformed_trusted_pubkey_and_nonzero_reserved_bytes() {
    use helonium::rt::plugin_capsule::{decode_and_verify_hplug_trusted, encode_hplug, host_arch_id, parse_trusted_pubkey_str, PluginCapsule};
    use helonium::rt::plugin_capsule_v3::{decode_and_verify_hplug_v3, encode_hplug_v3, CapsuleSlice, UniversalCapsule, ARCH_WASM32};
    assert_eq!(parse_trusted_pubkey_str("").unwrap(), None);
    assert_eq!(parse_trusted_pubkey_str("   ").unwrap(), None);
    assert!(parse_trusted_pubkey_str("deadbeef").is_err());
    assert!(parse_trusted_pubkey_str(&"zz".repeat(32)).is_err());
    assert_eq!(parse_trusted_pubkey_str(&"aa".repeat(32)).unwrap(), Some([0xaa; 32]));
    let (mut cap_bytes, mut v3_cap) = (
        encode_hplug(&PluginCapsule { arch_id: host_arch_id(), cap_mask: 0, abi_hash: [0u8; 32], blob: vec![1, 2, 3, 4] }),
        UniversalCapsule {
            cap_mask: 0, abi_hash: [7u8; 32], pubkey: None,
            slices: vec![CapsuleSlice { kind: ARCH_WASM32, os_mask: 0, blake3: helonium::blake3::hash_bytes(b"\x00asm\x01\x00\x00\x00"), bytes: b"\x00asm\x01\x00\x00\x00".to_vec() }],
        },
    );
    let _ = &mut v3_cap;
    assert!(decode_and_verify_hplug_trusted(&cap_bytes, None, None).is_ok());
    cap_bytes[9] = 1;
    assert!(decode_and_verify_hplug_trusted(&cap_bytes, None, None).is_err());
    let v3_bytes = encode_hplug_v3(&v3_cap, None);
    assert!(decode_and_verify_hplug_v3(&v3_bytes, Some(&[7u8; 32]), None).is_ok());
    assert!(decode_and_verify_hplug_v3(&v3_bytes, Some(&[8u8; 32]), None).is_err());
    for (idx, val) in [(48, 2), (49, 1), (52, 1), (116, 1), (150, 1)] {
        let mut bad = v3_bytes.clone();
        bad[idx] = val;
        assert!(decode_and_verify_hplug_v3(&bad, None, None).is_err(), "v3 bad byte at {idx}");
    }
}
