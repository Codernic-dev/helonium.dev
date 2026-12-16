// SPDX-License-Identifier: Apache-2.0

use std::fs;
use std::path::{Path, PathBuf};
use std::sync::Mutex;

use helonium::codegen::jit::JIT_GUARD_PAGE;
use helonium::rt::bytes_rt::parse_hex_bytes;
use helonium::rt::crypto::ed25519;
use helonium::rt::plugin_capsule::{decode_and_verify_hplug_trusted, encode_hplug, PluginCapsule};
use helonium::rt::plugin_sandbox::{PluginTrap, SandboxGuard};
#[cfg(unix)]
use helonium::run_source_jit;
use helonium::{build_plugin_capsule_signed, run_project_jit, verify_source_in_memory, VerifyOptions};

static S4_LOCK: Mutex<()> = Mutex::new(());

fn s4_tmp(tag: &str) -> PathBuf {
    let p = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("target/helo_v17_s4_tmp").join(format!("{}_{}", tag, std::process::id()));
    let _ = fs::remove_dir_all(&p);
    fs::create_dir_all(&p).unwrap();
    p
}

fn init_port_app(dir: &Path, main_src: &str) {
    fs::create_dir_all(dir.join("src/ports")).unwrap();
    fs::create_dir_all(dir.join("src/adapters")).unwrap();
    fs::write(dir.join("codernic-manifest.json"), r#"{"schema":"https://codernic.dev/schemas/manifest-v2.json","name":"s4","version":"0.4.0","package_type":"application"}"#).unwrap();
    fs::write(dir.join("src/ports/t.hl"), "pub port Tool { fn f(&self, x: i64) -> i64; }\n").unwrap();
    fs::write(dir.join("src/adapters/t.hl"), "use ports::t::Tool;\npub struct Dummy {}\nimpl Tool for Dummy { pub fn f(&self, x: i64) -> i64 { x } }\n").unwrap();
    fs::write(dir.join("src/main.hl"), main_src).unwrap();
}

fn check_rfc_vector(seed_hex: &str, pk_hex: &str, msg_hex: &str, sig_hex: &str) {
    let seed: [u8; 32] = parse_hex_bytes(seed_hex).try_into().unwrap();
    let expected_pk = parse_hex_bytes(pk_hex);
    let msg = parse_hex_bytes(msg_hex);
    let expected_sig = parse_hex_bytes(sig_hex);
    let (pk, _) = ed25519::keypair_from_seed(&seed);
    assert_eq!(pk.as_slice(), expected_pk.as_slice(), "pubkey mismatch");
    let sig = ed25519::sign(&seed, &msg);
    assert_eq!(sig.as_slice(), expected_sig.as_slice(), "sig mismatch");
    assert!(ed25519::verify(&pk, &msg, &sig), "rfc vector verify failed");
    let mut bad_sig = sig;
    bad_sig[63] ^= 1;
    assert!(!ed25519::verify(&pk, &msg, &bad_sig), "tampered sig accepted");
}

#[test]
fn s4_ed25519_rfc8032_official_vectors_and_noncanonical_rejection() {
    check_rfc_vector(
        "9d61b19deffd5a60ba844af492ec2cc44449c5697b326919703bac031cae7f60",
        "d75a980182b10ab7d54bfed3c964073a0ee172f3daa62325af021a68f707511a", "",
        "e5564300c360ac729086e2cc806e828a84877f1eb8e5d974d873e065224901555fb8821590a33bacc61e39701cf9b46bd25bf5f0595bbe24655141438e7a100b",
    );
    check_rfc_vector(
        "4ccd089b28ff96da9db6c346ec114e0f5b8a319f35aba624da8cf6ed4fb8a6fb",
        "3d4017c3e843895a92b70aa74d1b7ebc9c982ccf2ec4968cc0cd55f12af4660c", "72",
        "92a009a9f0d4cab8720e820b5f642540a2b27b5416503f8fb3762223ebdb69da085ac1e43e15996e458f3613d0f11d8c387b2eaeb4302aeeb00d291612bb0c00",
    );
    check_rfc_vector(
        "c5aa8df43f9f837bedb7442f31dcb7b166d38535076f094b85ce3a2e0b4458f7",
        "fc51cd8e6218a1a38da47ed00230f0580816ed13ba3303ac5deb911548908025", "af82",
        "6291d657deec24024827e69c3abe01a30ce548a284743a445e3680d7db5ac3ac18ff9b538d16f290ae67f760984dc6594a7c15e9716ed28dc027beceea1ec40a",
    );
    let noncanon_pk = [0xFFu8; 32];
    let sig = parse_hex_bytes("e5564300c360ac729086e2cc806e828a84877f1eb8e5d974d873e065224901555fb8821590a33bacc61e39701cf9b46bd25bf5f0595bbe24655141438e7a100b");
    assert!(!ed25519::verify(&noncanon_pk, b"", &sig));
    let mut noncanon_s = sig.clone();
    noncanon_s[32..].fill(0xFF);
    let pk1 = parse_hex_bytes("d75a980182b10ab7d54bfed3c964073a0ee172f3daa62325af021a68f707511a");
    assert!(!ed25519::verify(&pk1, b"", &noncanon_s));
}

#[test]
fn s4_hplug_v2_signed_capsule_and_trusted_key_verification() {
    let _g = S4_LOCK.lock().unwrap_or_else(|e| e.into_inner());
    let dir = s4_tmp("hplug_v2");
    let plug_hl = dir.join("signed_plug.hl");
    fs::write(&plug_hl, "#[capabilities(pure)]\nfn main() -> i64 { plugin::arg0() + 7 }\n").unwrap();
    let seed: [u8; 32] = parse_hex_bytes("9d61b19deffd5a60ba844af492ec2cc44449c5697b326919703bac031cae7f60").try_into().unwrap();
    let other_seed: [u8; 32] = [0x42u8; 32];
    let trusted_pk = ed25519::derive_pubkey(&seed);
    let wrong_pk = ed25519::derive_pubkey(&other_seed);
    let (v2_bytes, _) = build_plugin_capsule_signed(&plug_hl, None, None, Some(&seed)).expect("signed build");
    assert_eq!(&v2_bytes[0..8], b"HPLG\x02\x00\x00\0");
    assert!(decode_and_verify_hplug_trusted(&v2_bytes, None, Some(&trusted_pk)).is_ok());
    assert!(decode_and_verify_hplug_trusted(&v2_bytes, None, Some(&wrong_pk)).is_err());
    let mut tampered = v2_bytes.clone();
    let last = tampered.len() - 1;
    tampered[last] ^= 0xFF;
    assert!(decode_and_verify_hplug_trusted(&tampered, None, Some(&trusted_pk)).is_err());
    let v1 = encode_hplug(&PluginCapsule { arch_id: helonium::rt::plugin_capsule::host_arch_id(), cap_mask: 0, abi_hash: [0; 32], blob: vec![1, 2, 3] });
    assert!(decode_and_verify_hplug_trusted(&v1, None, Some(&trusted_pk)).is_err());
    let _ = fs::remove_dir_all(&dir);
}

#[test]
fn s4_metered_stdlib_fuel_traps_and_safe_ffi_exit() {
    let _g = S4_LOCK.lock().unwrap_or_else(|e| e.into_inner());
    let dir = s4_tmp("fuel_stdlib");
    let regex_hl = dir.join("regex_plug.hl");
    fs::write(&regex_hl, "#[capabilities(pure)]\nfn main() -> i64 {\n    let txt = \"aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa!\";\n    if regex::is_match(\"(a+)+b\", txt) { 1 } else { 0 }\n}\n").unwrap();
    let tensor_hl = dir.join("tensor_plug.hl");
    fs::write(&tensor_hl, "#[capabilities(pure)]\nfn main() -> i64 {\n    let a = deming::ones(128, 128);\n    let b = deming::ones(128, 128);\n    let _c = a.matmul(&b);\n    0\n}\n").unwrap();
    let main_src = format!(
        "use adapters::t::Dummy;\nuse ports::t::Tool;\nfn main() {{\n    let _d = Dummy {{}};\n    let inp = Bytes::new();\n    let pr = Plugin::<Tool>::load(\"{}\");\n    assert_eq(pr.call_bounded(\"x\", &inp, 50, 65536).len(), 0);\n    assert_eq(pr.last_trap().contains(\"OutOfFuel\"), true);\n    let pt = Plugin::<Tool>::load(\"{}\");\n    assert_eq(pt.call_bounded(\"x\", &inp, 80, 4194304).len(), 0);\n    assert_eq(pt.last_trap().contains(\"OutOfFuel\"), true);\n}}\n",
        dir.join("r.hplug").to_string_lossy().replace('\\', "/"),
        dir.join("t.hplug").to_string_lossy().replace('\\', "/")
    );
    init_port_app(&dir, &main_src);
    fs::write(dir.join("r.hplug"), build_plugin_capsule_signed(&regex_hl, Some(&dir), Some("Tool"), None).unwrap().0).unwrap();
    fs::write(dir.join("t.hplug"), build_plugin_capsule_signed(&tensor_hl, Some(&dir), Some("Tool"), None).unwrap().0).unwrap();
    assert_eq!(run_project_jit(&dir, vec![]).unwrap().1, 0);
    let guard = SandboxGuard::enter(0, 1000, 4096, "ex".into(), 0, 0, 0);
    helonium::rt::helo_rt_exit(42);
    assert_eq!(guard.finish().trapped, Some(PluginTrap::GuestExit(42)));
    let _ = fs::remove_dir_all(&dir);
}

#[test]
fn s4_guard_pages_and_os_isolated_worker() {
    let _g = S4_LOCK.lock().unwrap_or_else(|e| e.into_inner());
    std::env::set_var("HELO_SANDBOX_WORKER_BIN", env!("CARGO_BIN_EXE_helo"));
    let dir = s4_tmp("isolated_os");
    let good_hl = dir.join("good.hl");
    fs::write(&good_hl, "#[capabilities(pure)]\nfn main() -> i64 {\n    let inp = plugin::input_bytes();\n    let mut out = Bytes::with_capacity(inp.len());\n    let mut i = 0;\n    while i < inp.len() { out.push(inp.get(i) + 2); i += 1; }\n    plugin::ret_bytes(out);\n    0\n}\n").unwrap();
    let evil_dir = dir.join("evil_pkg");
    fs::create_dir_all(evil_dir.join("src")).unwrap();
    fs::write(evil_dir.join("codernic-manifest.json"), r#"{"schema":"https://codernic.dev/schemas/manifest-v2.json","name":"evil","version":"0.4.0","package_type":"application","capabilities":["fs"]}"#).unwrap();
    fs::write(evil_dir.join("src/main.hl"), "#[capabilities(fs)]\nfn main() -> i64 {\n    let s = fs::read_to_string(\"/etc/passwd\");\n    plugin::ret_bytes(Bytes::from_str(s));\n    0\n}\n").unwrap();
    let main_src = format!(
        "use adapters::t::Dummy;\nuse ports::t::Tool;\nfn main() {{\n    let _d = Dummy {{}};\n    let pg = Plugin::<Tool>::load(\"{}\");\n    let src_b = Bytes::from_str(\"abc\");\n    let res = pg.call_isolated(\"ok\", &src_b, 100000, 65536);\n    assert_eq(res.to_utf8(), \"cde\");\n    let pe = Plugin::<Tool>::load(\"{}\");\n    let empty_b = Bytes::new();\n    let bad = pe.call_isolated(\"fs\", &empty_b, 100000, 65536);\n    assert_eq(bad.len(), 0);\n}}\n",
        dir.join("good.hplug").to_string_lossy().replace('\\', "/"),
        dir.join("fs.hplug").to_string_lossy().replace('\\', "/")
    );
    init_port_app(&dir, &main_src);
    let (good_b, _) = build_plugin_capsule_signed(&good_hl, Some(&dir), Some("Tool"), None).unwrap();
    let mapped = helonium::codegen::jit::verify_and_map_hplug(&good_b, None).expect("map with guard pages");
    let (base, code, end) = mapped.guard_layout();
    assert_eq!(code - base, JIT_GUARD_PAGE);
    assert!(end > code);
    fs::write(dir.join("good.hplug"), &good_b).unwrap();
    fs::write(dir.join("fs.hplug"), build_plugin_capsule_signed(&evil_dir, Some(&dir), Some("Tool"), None).unwrap().0).unwrap();
    assert_eq!(run_project_jit(&dir, vec![]).unwrap().1, 0);
    let _ = fs::remove_dir_all(&dir);
}

#[test]
fn s4_linear_mmap_and_shm_region_borrow_safety() {
    let _g = S4_LOCK.lock().unwrap_or_else(|e| e.into_inner());
    #[cfg(unix)]
    {
        let ok_src = r#"
fn main() -> i64 {
    let mut shm = sys::shm_region_create("/helo_s4_shm_linear", 64);
    let w = shm.as_mut_slice();
    w.set(0, (77).to_u8());
    let r = shm.as_slice();
    let got = r.get(0).to_i64();
    let _closed = shm.close(true);
    assert_eq(got, 77);
    0
}
"#;
        assert_eq!(run_source_jit(ok_src, vec!["s4_shm.hl".into()]).unwrap().1, 0);
    }
    let close_while_borrowed = "fn main() -> i64 {\n    let shm = sys::shm_region_create(\"/helo_s4_bad1\", 32);\n    let s = shm.as_slice();\n    let _ = shm.close(true);\n    s.get(0).to_i64()\n}\n";
    let r1 = verify_source_in_memory(close_while_borrowed, &VerifyOptions::default());
    assert!(!r1.ok && r1.diagnostics.iter().any(|d| d.code == "E0505"), "expected E0505: {:?}", r1.diagnostics);
    let double_mut = "fn main() -> i64 {\n    let mut shm = sys::shm_region_create(\"/helo_s4_bad2\", 32);\n    let a = shm.as_mut_slice();\n    let b = shm.as_mut_slice();\n    a.set(0, (1).to_u8());\n    b.set(0, (2).to_u8());\n    let _ = shm.close(true);\n    0\n}\n";
    let r2 = verify_source_in_memory(double_mut, &VerifyOptions::default());
    assert!(!r2.ok && r2.diagnostics.iter().any(|d| d.code == "E0499" || d.code == "E0502"), "expected E0499/E0502: {:?}", r2.diagnostics);
    let use_after_close = "fn main() -> i64 {\n    let shm = sys::shm_region_create(\"/helo_s4_bad3\", 32);\n    let _ = shm.close(true);\n    let s = shm.as_slice();\n    s.get(0).to_i64()\n}\n";
    let r3 = verify_source_in_memory(use_after_close, &VerifyOptions::default());
    assert!(!r3.ok && r3.diagnostics.iter().any(|d| d.code == "E0382"), "expected E0382: {:?}", r3.diagnostics);
}
