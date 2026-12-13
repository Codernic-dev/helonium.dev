// SPDX-License-Identifier: Apache-2.0

use std::fs;
use helonium::coc::{build_universal_caf, inspect_universal_caf, run_universal_caf};
use helonium::codegen::Target;
use helonium::rt::crypto::ed25519;

#[test]
fn p5_universal_caf_v2_reproducible_signed_and_wasm_fallback() {
    let dir = std::env::temp_dir().join(format!("helo_p5_caf_{}", std::process::id()));
    let _ = fs::remove_dir_all(&dir);
    fs::create_dir_all(dir.join("src")).expect("mkdir");
    let src = concat!(
        "#[capabilities(\"gpu\")]\n",
        "#[kernel]\n",
        "pub fn add_f(a: f32, b: f32) -> f32 { a + b }\n",
        "fn main() -> i64 {\n",
        "    let x = 20 + 22;\n",
        "    if x == 42 { 0 } else { 1 }\n",
        "}\n",
    );
    fs::write(dir.join("src/main.hl"), src).expect("write main.hl");

    let seed = [0x33u8; 32];
    let (pk, _) = ed25519::keypair_from_seed(&seed);
    let caf1 = dir.join("app1.caf");
    let caf2 = dir.join("app2.caf");

    let r1 = build_universal_caf(&dir, &caf1, None, Some(&seed)).expect("build caf1");
    let r2 = build_universal_caf(&dir, &caf2, None, Some(&seed)).expect("build caf2");
    if r1.blake3_hex != r2.blake3_hex {
        let i1 = inspect_universal_caf(&fs::read(&caf1).unwrap(), Some(&pk)).unwrap();
        let i2 = inspect_universal_caf(&fs::read(&caf2).unwrap(), Some(&pk)).unwrap();
        let diffs: Vec<_> = i1.entries.iter().zip(i2.entries.iter())
            .filter(|(a, b)| a.blake3 != b.blake3)
            .map(|(a, _)| a.path.clone()).collect();
        panic!("non-deterministic entries: {:?}", diffs);
    }

    let bytes = fs::read(&caf1).expect("read caf1");
    let idx = inspect_universal_caf(&bytes, Some(&pk)).expect("inspect caf1");
    assert!(idx.signed);
    for expected in [
        "bin/linux-x64", "bin/linux-arm64", "bin/macos-universal", "bin/windows-x64.exe",
        "bin/wasm32-wasi.wasm", "bin/wasm32-web.wasm", "web/wasm32-web.mjs",
        "gpu/kernels.ptx", "gpu/kernels.spv", "gpu/kernels.metal", "gpu/kernels.wgsl",
        "targets.json",
    ] {
        assert!(idx.entries.iter().any(|e| e.path == expected), "missing `{expected}`");
    }

    // Wrong key & tampered byte rejection
    assert!(inspect_universal_caf(&bytes, Some(&[0x77u8; 32])).is_err());
    let mut bad = bytes.clone();
    let end = bad.len() - 1;
    bad[end] ^= 1;
    assert!(inspect_universal_caf(&bad, Some(&pk)).is_err());

    // Native execution on host
    let (code_nat, mode_nat) = run_universal_caf(&caf1, &[], Some(&pk)).expect("run native caf");
    assert_eq!(code_nat, 0);
    assert_eq!(mode_nat, Target::host().name());

    // WASM32-only fallback execution
    let caf_wasm = dir.join("wasm_only.caf");
    build_universal_caf(&dir, &caf_wasm, Some(&[Target::Wasm32Wasi]), Some(&seed)).expect("build wasm caf");
    let (code_w, mode_w) = run_universal_caf(&caf_wasm, &[], Some(&pk)).expect("run wasm fallback caf");
    assert_eq!(code_w, 0);
    assert_eq!(mode_w, "wasm32-vm-fallback");

    let _ = fs::remove_dir_all(&dir);
}
