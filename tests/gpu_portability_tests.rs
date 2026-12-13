// SPDX-License-Identifier: Apache-2.0

use helonium::codegen::cuda::validate_ptx_text;
use helonium::codegen::spirv::validate_spirv_binary;
use helonium::codegen::wasm32::web_loader::generate_webgpu_mjs_loader;
use helonium::codegen::wgsl::validate_wgsl_text;
use helonium::codegen::Target;
use helonium::compile_source;
use helonium::ir::lower_to_gpu_ir;

#[test]
fn p1_multi_gpu_cuda_ptx_wgsl_metal_spirv_parity() {
    let src = concat!(
        "#[capabilities(\"gpu\")]\n",
        "#[kernel]\npub fn vec_math(a: f32, b: f32) -> f32 { (a + b).exp().clamp((0.0).to_f32(), (10.0).to_f32()) }\n",
        "#[kernel]\npub fn bitnet_gemv(w: &[u8], x: &[i8], out: &mut [i32]) {\n",
        "    simd::ternary_matvec(w, x, out, 4, 16);\n}\n",
        "fn main() -> i64 {\n",
        "    let mut w = Bytes::with_capacity(16); let mut x = Bytes::with_capacity(16); let mut o = Bytes::with_capacity(16);\n",
        "    let mut i = 0; while i < 16 { w.push(0); x.push(1); o.push(0); i += 1; }\n",
        "    bitnet_gemv(w.as_slice(), x.as_i8_slice(), o.as_mut_i32_slice());\n",
        "    let _v = vec_math((1.0).to_f32(), (2.0).to_f32()); 0\n}\n",
    );

    let ptx_art = compile_source(src, Target::CudaPtx).expect("cuda-ptx");
    let ptx_sum = validate_ptx_text(&ptx_art.binary).expect("valid PTX");
    assert_eq!(ptx_sum.address_size, 64);
    assert!(ptx_sum.entry_points.iter().any(|n| n == "vec_math"));
    assert!(ptx_sum.entry_points.iter().any(|n| n == "bitnet_gemv"));
    let ptx_str = String::from_utf8(ptx_art.binary).expect("utf8 ptx");
    assert!(ptx_str.contains("ex2.approx.f32") && ptx_str.contains("ld.global.u8"));

    let wgsl_art = compile_source(src, Target::WgslCompute).expect("wgsl");
    let wgsl_sum = validate_wgsl_text(&wgsl_art.binary).expect("valid WGSL");
    assert!(wgsl_sum.workgroup_size_declared);
    assert!(wgsl_sum.entry_points.iter().any(|n| n == "vec_math"));
    assert!(wgsl_sum.entry_points.iter().any(|n| n == "bitnet_gemv"));
    let wgsl_str = String::from_utf8(wgsl_art.binary).expect("utf8 wgsl");
    assert!(wgsl_str.contains("exp(") && wgsl_str.contains("clamp("));

    let msl_art = compile_source(src, Target::MetalCompute).expect("metal");
    let msl_str = String::from_utf8(msl_art.binary).expect("utf8 msl");
    assert!(msl_str.contains("exp(") && msl_str.contains("simd_sum("));

    let spv_art = compile_source(src, Target::SpirvCompute).expect("spirv");
    let spv_sum = validate_spirv_binary(&spv_art.binary).expect("valid SPIR-V");
    assert!(spv_sum.entry_points.iter().any(|n| n == "bitnet_gemv"));

    let gpu_ir = lower_to_gpu_ir(&ptx_art.ir).expect("gpu ir");
    assert!(gpu_ir.kernels.iter().any(|k| k.name == "bitnet_gemv"));

    let loader = generate_webgpu_mjs_loader("kernels.wgsl", "bitnet_gemv");
    assert!(loader.contains("navigator.gpu") && loader.contains("createComputePipeline"));
}

#[test]
fn p1_target_parse_and_cli_targets_list() {
    assert_eq!(Target::parse("cuda"), Some(Target::CudaPtx));
    assert_eq!(Target::parse("cuda-ptx"), Some(Target::CudaPtx));
    assert_eq!(Target::parse("ptx"), Some(Target::CudaPtx));
    assert_eq!(Target::parse("wgsl"), Some(Target::WgslCompute));
    assert_eq!(Target::parse("webgpu"), Some(Target::WgslCompute));
    assert_eq!(Target::CudaPtx.default_extension(), ".ptx");
    assert_eq!(Target::WgslCompute.default_extension(), ".wgsl");
}
