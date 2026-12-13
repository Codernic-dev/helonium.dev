// SPDX-License-Identifier: Apache-2.0

use std::fs;
use helonium::build_universal_plugin_capsule;
use helonium::codegen::cuda::validate_ptx_text;
use helonium::rt::crypto::ed25519;
use helonium::rt::plugin_capsule_v3::{
    decode_and_verify_hplug_v3, encode_hplug_v3, UniversalCapsule, ARCH_WASM32, PAYLOAD_GPU_METAL,
    PAYLOAD_GPU_PTX, PAYLOAD_GPU_SPIRV, PAYLOAD_GPU_WGSL,
};
use helonium::rt::plugin_rt::{call_plugin_i64, get_plugin_gpu_slice, load_plugin};

#[test]
fn p3_universal_hplug_v3_native_and_wasm32_fallback() {
    let dir = std::env::temp_dir().join(format!("helo_p3_plug_{}", std::process::id()));
    let _ = fs::remove_dir_all(&dir);
    fs::create_dir_all(dir.join("src")).expect("mkdir");
    let src = concat!(
        "#[capabilities(pure)]\n",
        "#[export]\n",
        "pub fn calc(a: i64, b: i64) -> i64 { a * 2 + b }\n",
        "#[capabilities(pure)]\n",
        "#[kernel]\n",
        "pub fn vec_k(a: f32, b: f32) -> f32 { a + b }\n",
        "fn main() {\n",
        "    let a = plugin::arg0();\n",
        "    let b = plugin::arg1();\n",
        "    plugin::ret(calc(a, b));\n",
        "}\n",
    );
    fs::write(dir.join("src/main.hl"), src).expect("write");

    let seed = [0x42u8; 32];
    let (pk, _) = ed25519::keypair_from_seed(&seed);
    let (bytes, _hex) = build_universal_plugin_capsule(&dir, None, None, Some(&seed))
        .expect("build universal v3");
    let cap = decode_and_verify_hplug_v3(&bytes, None, Some(&pk)).expect("verify v3");
    assert!(cap.slices.iter().any(|s| s.kind == ARCH_WASM32));
    for gk in [PAYLOAD_GPU_PTX, PAYLOAD_GPU_SPIRV, PAYLOAD_GPU_METAL, PAYLOAD_GPU_WGSL] {
        assert!(cap.slices.iter().any(|s| s.kind == gk), "missing gpu slice {gk}");
    }
    let ptx = cap.slices.iter().find(|s| s.kind == PAYLOAD_GPU_PTX).unwrap();
    assert!(validate_ptx_text(&ptx.bytes).is_ok());

    // Tamper & wrong key rejection
    let wrong_pk = [0x99u8; 32];
    assert!(decode_and_verify_hplug_v3(&bytes, None, Some(&wrong_pk)).is_err());
    let mut bad = bytes.clone();
    let last = bad.len() - 1;
    bad[last] ^= 0xFF;
    assert!(decode_and_verify_hplug_v3(&bad, None, Some(&pk)).is_err());

    // Load native slice on host and call
    let native_path = dir.join("univ.hplug");
    fs::write(&native_path, &bytes).expect("write hplug");
    let abi_zero = "00".repeat(32);
    let h_nat = load_plugin(native_path.to_str().unwrap(), &abi_zero, 0x7FF).expect("load native v3");
    assert_eq!(call_plugin_i64(h_nat, "calc", 10, 22), 42);
    assert!(get_plugin_gpu_slice(h_nat, PAYLOAD_GPU_PTX).is_some());

    // Strip native slices leaving only WASM32 + GPU -> verify transparent WASM32 VM fallback
    let wasm_only_slices: Vec<_> = cap.slices.into_iter()
        .filter(|s| s.kind == ARCH_WASM32 || s.kind >= PAYLOAD_GPU_PTX)
        .collect();
    let wasm_cap = UniversalCapsule {
        cap_mask: cap.cap_mask,
        abi_hash: cap.abi_hash,
        slices: wasm_only_slices,
        pubkey: None,
    };
    let wasm_bytes = encode_hplug_v3(&wasm_cap, Some(&seed));
    let wasm_path = dir.join("wasm_only.hplug");
    fs::write(&wasm_path, &wasm_bytes).expect("write wasm-only hplug");
    let h_wasm = load_plugin(wasm_path.to_str().unwrap(), &abi_zero, 0x7FF).expect("load wasm fallback");
    assert_eq!(call_plugin_i64(h_wasm, "calc", 10, 22), 42);
    let _ = fs::remove_dir_all(&dir);
}
