// Copyright (c) Tadeop. All rights reserved.
// End-to-end tests for Strangler-Fig FFI bridge generation and Sema/Oracle auto-repair loops.

use std::fs;
use std::path::{Path, PathBuf};
use std::process::Command;

use helo_migrate::verify::repair::run_closed_loop_repairs;
use helo_migrate::{
    convert_rust_to_helonium, generate_strangler_bridge, verify_existing_helo, ConvertOptions,
};

fn temp_dir(tag: &str) -> PathBuf {
    let dir = std::env::temp_dir().join(format!("helo_mig_{}_{}", tag, std::process::id()));
    let _ = fs::remove_dir_all(&dir);
    fs::create_dir_all(&dir).expect("mkdir temp");
    dir
}

fn write_ffi_rust_fixture(root: &Path) {
    fs::create_dir_all(root.join("src")).expect("mkdir src");
    fs::write(
        root.join("Cargo.toml"),
        "[package]\nname = \"crc_kernel\"\nversion = \"0.1.0\"\nedition = \"2021\"\n",
    )
    .expect("write Cargo.toml");

    let lib_rs = concat!(
        "pub unsafe fn raw_ptr_checksum(seed: i64, step: i64) -> i64 {\n",
        "    let mut val = seed;\n",
        "    let p: *const i64 = &step as *const i64;\n",
        "    val = val + *p;\n    val\n}\n\n",
        "#[no_mangle]\npub extern \"C\" fn clamp_basis_points(bps: i64) -> i64 {\n",
        "    if bps < 0 { 0 } else if bps > 10000 { 10000 } else { bps }\n}\n\n",
        "#[test]\nfn test_clamp_bps() {\n",
        "    assert_eq!(clamp_basis_points(-5), 0);\n",
        "    assert_eq!(clamp_basis_points(250), 250);\n",
        "    assert_eq!(clamp_basis_points(99999), 10000);\n}\n",
    );
    fs::write(root.join("src/lib.rs"), lib_rs).expect("write lib.rs");
}

#[test]
fn test_strangler_fig_ffi_bridge_and_sdk_bindings() {
    let base = temp_dir("ffi");
    let (rust_dir, helo_dir) = (base.join("rust_crc"), base.join("helo_crc"));
    write_ffi_rust_fixture(&rust_dir);

    let opts = ConvertOptions { verify: true, run_tests: true, build_native: false, emit_ffi_bridge: true, ..Default::default() };
    let out = convert_rust_to_helonium(&rust_dir, &helo_dir, opts).expect("convert_rust_to_helonium");
    let ver = out.verification.expect("verification report");
    if !ver.diagnostics.is_empty() {
        eprintln!("FFI DIAGNOSTICS:\n{}", ver.diagnostics.join("\n"));
    }
    assert!(out.ffi_bridge_fns >= 1, "expected unsafe fn to bridge via extern C");
    assert!(ver.check_ok && ver.oracle_ok);
    assert_eq!(ver.tests_ok, Some(true));

    let bridge = generate_strangler_bridge(&rust_dir, &helo_dir).expect("generate_strangler_bridge");
    assert!(!bridge.bridged_rust_fns.is_empty());
    assert!(helo_dir.join("sdk/crc_kernel.h").is_file());
    assert!(helo_dir.join("sdk/crc_kernel_ffi.rs").is_file());
    assert!(helo_dir.join("sdk/crc_kernel.d.ts").is_file());

    let bridge_crate = helo_dir.join("rust_ffi_bridge");
    assert!(bridge_crate.join("Cargo.toml").is_file());
    let st = Command::new("cargo")
        .args(["check", "--offline", "--manifest-path"])
        .arg(bridge_crate.join("Cargo.toml"))
        .env("CARGO_BUILD_JOBS", "1")
        .status()
        .expect("cargo check rust_ffi_bridge");
    assert!(st.success(), "expected generated rust_ffi_bridge crate to compile cleanly");

    let _ = fs::remove_dir_all(&base);
}

#[test]
fn test_auto_repair_clone_buf_and_capability_o502() {
    let helo_dir = temp_dir("repair");
    fs::create_dir_all(helo_dir.join("src/domain")).expect("mkdir domain");
    fs::create_dir_all(helo_dir.join("src/adapters")).expect("mkdir adapters");

    let manifest = "{\n  \"name\": \"repair_demo\",\n  \"version\": \"0.1.0\",\n  \"package_type\": \"application\",\n  \"capabilities\": []\n}\n";
    fs::write(helo_dir.join("codernic-manifest.json"), manifest).expect("write manifest");
    fs::write(helo_dir.join("src/domain/buf_ops.hl"), "#[pure]\npub fn buf_len(b: Bytes) -> i64 {\n    b.len()\n}\n")
        .expect("write domain");
    fs::write(helo_dir.join("src/adapters/probe.hl"), "pub fn probe_tmp() -> bool {\n    fs::exists(\"/tmp\")\n}\n")
        .expect("write adapter");

    let main_hl = concat!(
        "use adapters::probe::probe_tmp;\n",
        "use domain::buf_ops::buf_len;\n\n",
        "fn main() {\n",
        "    let payload = Bytes::from_str(\"sovereign\");\n",
        "    let a = buf_len(payload);\n",
        "    let b = buf_len(payload);\n",
        "    let ok = probe_tmp();\n",
        "    assert_eq(a + b, 18);\n",
        "    assert_eq(ok, true);\n}\n",
    );
    fs::write(helo_dir.join("src/main.hl"), main_hl).expect("write main.hl");

    let mut repairs = Vec::new();
    run_closed_loop_repairs(&helo_dir, &mut repairs);
    let vr = verify_existing_helo(&helo_dir, false, false);
    if !vr.diagnostics.is_empty() {
        eprintln!("REPAIR DIAGNOSTICS:\n{}", vr.diagnostics.join("\n"));
    }
    assert!(repairs.len() >= 2, "expected O502 capability and E0382 clone_buf repairs, got {:?}", repairs);
    assert!(vr.check_ok && vr.oracle_ok);

    let _ = fs::remove_dir_all(&helo_dir);
}
