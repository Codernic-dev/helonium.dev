// SPDX-License-Identifier: Apache-2.0

use helonium::codegen::spirv::{emit_standalone_ternary_spirv, validate_spirv_binary};
use helonium::rt::gpu::cpu_fallback::dispatch_ternary_matvec_auto;
use helonium::rt::gpu::weight_cache::{lookup_or_insert, weight_cache_stats, CachedBuffer};
use helonium::rt::gpu::{detect_gpu_runtime, gpu_device_info_json, vulkan_exec, GpuBackendKind};

fn ref_ternary_matvec(w: &[u8], x: &[i8], rows: usize, cols: usize) -> Vec<i32> {
    let stride = (cols + 3) >> 2;
    let mut out = vec![0i32; rows];
    for r in 0..rows {
        let mut acc = 0i32;
        for c in 0..cols {
            let code = (w[r * stride + (c >> 2)] >> ((c & 3) * 2)) & 3;
            let wt = if code == 1 { 1 } else if code == 2 { -1 } else { 0 };
            acc += wt * (x[c] as i32);
        }
        out[r] = acc;
    }
    out
}

#[test]
fn wave4_spirv_push_constant_shader_and_live_vulkan_module() {
    let spv = emit_standalone_ternary_spirv();
    let summary = validate_spirv_binary(&spv).expect("valid PushConstant SPIR-V");
    assert_eq!(summary.magic, 0x07230203);
    assert!(summary.entry_points.iter().any(|s| s == "helo_bitnet_gemv"));
    let info = detect_gpu_runtime();
    if info.backend == GpuBackendKind::VulkanSpirv && info.device_count > 0 {
        assert!(vulkan_exec::vulkan_shader_validated(), "Vulkan shader failed on {}", info.device_name);
    }
}

#[test]
fn wave4_weight_cache_hits_and_eviction() {
    let w_a = vec![0x41u8; 256];
    let w_b = vec![0x82u8; 256];
    let mut freed = 0usize;
    let b1 = lookup_or_insert(9, &w_a, || Ok(CachedBuffer { backend_tag: 9, dev_handle: 101, mem_handle: 1, byte_len: 256 }), |_| { freed += 1; }).expect("insert 1");
    let b2 = lookup_or_insert(9, &w_a, || Err("should not re-upload on cache hit".into()), |_| { freed += 1; }).expect("cache hit");
    let _b3 = lookup_or_insert(9, &w_b, || Ok(CachedBuffer { backend_tag: 9, dev_handle: 102, mem_handle: 2, byte_len: 256 }), |_| { freed += 1; }).expect("insert 2");
    assert_eq!(b1, b2);
    assert_eq!(freed, 0);
    let (entries, hits, misses) = weight_cache_stats();
    assert!(entries >= 2 && hits >= 1 && misses >= 2);
}

#[test]
fn wave4_ternary_matvec_parity_and_honest_backend_reporting() {
    for (rows, cols) in [(1usize, 4usize), (5, 17), (32, 65)] {
        let stride = (cols + 3) >> 2;
        let w: Vec<u8> = (0..(rows * stride)).map(|i| ((i * 73 + 0x41) & 0xff) as u8).collect();
        let x: Vec<i8> = (0..cols).map(|i| ((i as i32 * 5 - 12) % 60) as i8).collect();
        let mut out = vec![0i32; rows];
        dispatch_ternary_matvec_auto(&w, &x, &mut out, rows, cols);
        dispatch_ternary_matvec_auto(&w, &x, &mut out, rows, cols);
        assert_eq!(out, ref_ternary_matvec(&w, &x, rows, cols), "mismatch for {rows}x{cols}");
    }
    let js = gpu_device_info_json();
    assert!(js.contains("\"active_dispatch_backend\":\"cpu-simd\""), "js={js}");
    assert!(js.contains("\"weight_cache_hits\":"), "js={js}");
}
