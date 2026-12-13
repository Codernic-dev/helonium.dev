// SPDX-License-Identifier: Apache-2.0

use std::fs;
use std::path::PathBuf;
use std::sync::Mutex;
use helonium::codegen::spirv::validate_spirv_binary;
use helonium::codegen::Target;
use helonium::ir::IrSimdOp;
use helonium::rt::deming::simd_rt::{simd_axpy_f64, simd_dot_f64, simd_sum_f64};
use helonium::rt::store::{create_scalar_vec, read_scalar_vec};
use helonium::{audit_project, compile_project_with_opts, run_project_jit};

static TEST_LOCK: Mutex<()> = Mutex::new(());

fn temp_dir(name: &str) -> PathBuf {
    let p = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("target/helo_test_tmp")
        .join(format!("{}_{}", name, std::process::id()));
    let _ = fs::create_dir_all(&p);
    p
}

#[test]
fn v09_hardware_simd_dot_and_native_x64_encoding() {
    let _guard = TEST_LOCK.lock().unwrap_or_else(|e| e.into_inner());
    let mut v1 = Vec::with_capacity(128);
    let mut v2 = Vec::with_capacity(128);
    let mut expected_dot = 0.0f64;
    let mut expected_sum = 0.0f64;
    for i in 0..128 {
        let x = (i as f64) * 0.5 + 1.0;
        let y = (i as f64) * 0.25 - 0.5;
        expected_dot += x * y;
        expected_sum += x;
        v1.push(x.to_bits() as i64);
        v2.push(y.to_bits() as i64);
    }
    let h1 = create_scalar_vec(v1);
    let h2 = create_scalar_vec(v2.clone());
    let dot = simd_dot_f64(h1, h2);
    let sum = simd_sum_f64(h1);
    assert!((dot - expected_dot).abs() < 1e-9, "dot product mismatch");
    assert!((sum - expected_sum).abs() < 1e-9, "sum mismatch");
    let h_y = create_scalar_vec(v2);
    simd_axpy_f64(2.0, h1, h_y);
    let y_res = read_scalar_vec(h_y);
    let y0 = f64::from_bits(y_res[0] as u64);
    assert!((y0 - (2.0 * 1.0 + (-0.5))).abs() < 1e-9, "axpy element 0 mismatch");

    let enc_add = helonium::codegen::x86_64::inst_simd::encode_x64_simd_op(IrSimdOp::F64Add, 0, 1);
    assert_eq!(enc_add, vec![0x66, 0x0f, 0x58, 0xc1]);
    let enc_mul = helonium::codegen::x86_64::inst_simd::encode_x64_simd_op(IrSimdOp::F64Mul, 0, 1);
    assert_eq!(enc_mul, vec![0x66, 0x0f, 0x59, 0xc1]);
    let arm_add = helonium::codegen::arm64::inst_simd::encode_arm64_neon_op(IrSimdOp::F64Add, 0, 1, 2);
    assert_eq!(arm_add, 0x4e60d400 | (2 << 16) | (1 << 5));
}

#[test]
fn v09_deming_tape_autodiff_mlp_convergence() {
    let _guard = TEST_LOCK.lock().unwrap_or_else(|e| e.into_inner());
    let dir = temp_dir("mlp_conv");
    let p = |s: &str| dir.join(s);
    let _ = fs::create_dir_all(p("src"));
    let _ = fs::write(p("codernic-manifest.json"), r#"{"name":"mlp_app","version":"0.9.0","package_type":"application"}"#);
    let src = "fn main() -> i64 {\n    let x = deming::randn(16, 4, 101);\n    let y = deming::randn(16, 1, 202);\n    let mut w1 = deming::randn(4, 8, 303);\n    let mut b1 = deming::zeros(1, 8);\n    let mut w2 = deming::randn(8, 1, 404);\n    let mut m1 = deming::zeros(4, 8);\n    let mut v1 = deming::zeros(4, 8);\n    let mut m2 = deming::zeros(8, 1);\n    let mut v2 = deming::zeros(8, 1);\n    let mut tape = deming::tape_new();\n    let mut initial_loss = 0.0;\n    let mut final_loss = 0.0;\n    let mut step = 1;\n    while step <= 40 {\n        let x_id = tape.const_tensor(&x);\n        let y_id = tape.const_tensor(&y);\n        let w1_id = tape.var(&w1);\n        let b1_id = tape.var(&b1);\n        let w2_id = tape.var(&w2);\n        let h1 = tape.relu(tape.add(tape.matmul(x_id, w1_id), b1_id));\n        let pred = tape.matmul(h1, w2_id);\n        let loss_id = tape.mse(pred, y_id);\n        let loss = tape.backward(loss_id);\n        if step == 1 { initial_loss = loss; }\n        final_loss = loss;\n        let gw1 = tape.grad(w1_id);\n        let gw2 = tape.grad(w2_id);\n        deming::adamw_step(&mut w1, &gw1, &mut m1, &mut v1, 0.05, step);\n        deming::adamw_step(&mut w2, &gw2, &mut m2, &mut v2, 0.05, step);\n        tape.clear();\n        step = step + 1;\n    }\n    assert_eq(final_loss < initial_loss * 0.2, true);\n    0\n}\n";
    let _ = fs::write(p("src/main.hl"), src);
    let (_timings, code) = run_project_jit(&dir, Vec::new()).expect("JIT MLP convergence run failed");
    assert_eq!(code, 0);
    let _ = fs::remove_dir_all(&dir);
}

#[test]
fn v09_deming_pdca_rollback_and_i8_quant_and_dmg_blake3() {
    let _guard = TEST_LOCK.lock().unwrap_or_else(|e| e.into_inner());
    let pdca = helonium::rt::deming::pdca_loop::pdca_new(0.01);
    let mut weights = helonium::rt::deming::tensor_ops::tensor_ones(4, 4);
    helonium::rt::deming::pdca_loop::pdca_plan_snapshot(pdca, weights);
    let ok = helonium::rt::deming::pdca_loop::pdca_check_and_act(pdca, weights, 0.5);
    assert!(ok, "improving step should commit");

    let bad_weights = helonium::rt::deming::tensor_ops::tensor_randn(4, 4, 999);
    weights = bad_weights;
    let rejected = helonium::rt::deming::pdca_loop::pdca_check_and_act(pdca, weights, 50.0);
    assert!(!rejected, "loss spike must rollback");
    assert_eq!(helonium::rt::deming::pdca_loop::pdca_rollbacks(pdca), 1);
    let w_obj = helonium::rt::deming::tensor_ops::get_tensor(weights).unwrap();
    assert_eq!(w_obj.data, vec![1.0; 16], "weights must be restored to snapshot");

    let original = helonium::rt::deming::tensor_ops::tensor_randn(8, 8, 42);
    let q_bytes = helonium::rt::deming::quant_i8::quantize_tensor_i8(original);
    let deq = helonium::rt::deming::quant_i8::dequantize_tensor_i8(q_bytes, 8, 8, 0.02);
    let orig_t = helonium::rt::deming::tensor_ops::get_tensor(original).unwrap();
    let deq_t = helonium::rt::deming::tensor_ops::get_tensor(deq).unwrap();
    assert_eq!(orig_t.data.len(), deq_t.data.len());

    let dir = temp_dir("dmg_chk");
    let dmg_path = dir.join("model.dmg");
    let p_str = dmg_path.to_str().unwrap();
    assert!(helonium::rt::deming::checkpoint_dmg::deming_save_dmg(p_str, original));
    let loaded = helonium::rt::deming::checkpoint_dmg::deming_load_dmg(p_str);
    assert!(loaded.is_ok(), "clean checkpoint should load");

    let mut raw_dmg = fs::read(&dmg_path).unwrap();
    let last = raw_dmg.len() - 1;
    raw_dmg[last] ^= 0xFF; // flip 1 byte in checksum
    fs::write(&dmg_path, raw_dmg).unwrap();
    let corrupted = helonium::rt::deming::checkpoint_dmg::deming_load_dmg(p_str);
    assert!(corrupted.is_err(), "tampered DMG must fail BLAKE3 integrity check");
    let _ = fs::remove_dir_all(&dir);
}

#[test]
fn v09_spirv_and_metal_gpu_kernel_codegen() {
    let _guard = TEST_LOCK.lock().unwrap_or_else(|e| e.into_inner());
    let dir = temp_dir("gpu_kernels");
    let p = |s: &str| dir.join(s);
    let _ = fs::create_dir_all(p("src"));
    let _ = fs::write(p("codernic-manifest.json"), r#"{"name":"gpu_app","version":"0.9.0","package_type":"application","capabilities":["gpu"]}"#);
    let src = "#[capabilities(\"gpu\")]\n\n#[kernel]\npub fn vector_add(a: i64, b: i64) -> i64 {\n    a + b\n}\n\nfn main() -> i64 {\n    vector_add(10, 20)\n}\n";
    let _ = fs::write(p("src/main.hl"), src);

    let (art_spv, _, _) = compile_project_with_opts(&dir, Target::SpirvCompute, false).expect("SPIR-V compile failed");
    let summary = validate_spirv_binary(&art_spv.binary).expect("SPIR-V validation failed");
    assert_eq!(summary.magic, 0x07230203);
    assert!(summary.entry_points.contains(&"vector_add".to_string()));
    assert!(summary.function_count >= 1);

    let (art_metal, _, _) = compile_project_with_opts(&dir, Target::MetalCompute, false).expect("Metal compile failed");
    let metal_src = String::from_utf8(art_metal.binary).expect("invalid UTF-8 in metal code");
    assert!(metal_src.contains("kernel void vector_add("));
    assert!(metal_src.contains("using namespace metal;"));
    let _ = fs::remove_dir_all(&dir);
}

#[test]
fn v09_kernel_purity_o601_and_move_e0382_and_cap_fs_o502() {
    let _guard = TEST_LOCK.lock().unwrap_or_else(|e| e.into_inner());
    let dir = temp_dir("purity_tests");
    let p = |s: &str| dir.join(s);
    let _ = fs::create_dir_all(p("src"));
    let _ = fs::write(p("codernic-manifest.json"), r#"{"name":"pure_test","version":"0.9.0","package_type":"application","capabilities":["fs","gpu"]}"#);
    let src_o601 = "#[capabilities(\"fs\", \"gpu\")]\n#[kernel]\npub fn impure_kernel() {\n    let _s = fs::read_to_string(\"test.txt\");\n}\nfn main() {}\n";
    let _ = fs::write(p("src/main.hl"), src_o601);
    let err_o601 = audit_project(&dir).expect_err("O601 expected");
    assert!(err_o601.diags.iter().any(|d| d.code == "O601"), "missing O601 kernel purity error");

    let src_e0382 = "fn consume_tensor(t: Tensor) {}\nfn main() {\n    let t = deming::zeros(2, 2);\n    consume_tensor(t);\n    consume_tensor(t);\n}\n";
    let _ = fs::write(p("src/main.hl"), src_e0382);
    let err_e0382 = audit_project(&dir).expect_err("E0382 expected");
    assert!(err_e0382.diags.iter().any(|d| d.code == "E0382"), "missing E0382 use-after-move error");

    let _ = fs::write(p("codernic-manifest.json"), r#"{"name":"pure_test","version":"0.9.0","package_type":"application","capabilities":["pure"]}"#);
    let src_o502 = "#[capabilities(\"pure\")]\nfn main() {\n    let t = deming::zeros(2, 2);\n    let _ok = deming::save_dmg(\"m.dmg\", &t);\n}\n";
    let _ = fs::write(p("src/main.hl"), src_o502);
    let err_o502 = audit_project(&dir).expect_err("O502 expected");
    assert!(err_o502.diags.iter().any(|d| d.code == "O502"), "missing O502 capability error");
    let _ = fs::remove_dir_all(&dir);
}
