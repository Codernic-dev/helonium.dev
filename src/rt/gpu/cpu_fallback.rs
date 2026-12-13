// SPDX-License-Identifier: Apache-2.0

use crate::rt::simd_par::ternary_matvec_slice_cpu;
use super::{detect_gpu_runtime, set_active_dispatch_backend, GpuBackendKind};

pub fn dispatch_ternary_matvec_auto(
    w: &[u8],
    x: &[i8],
    out: &mut [i32],
    rows: usize,
    cols: usize,
) -> GpuBackendKind {
    if rows == 0 || cols == 0 {
        set_active_dispatch_backend(GpuBackendKind::CpuSimd);
        return GpuBackendKind::CpuSimd;
    }
    let info = detect_gpu_runtime();
    if info.backend == GpuBackendKind::CudaPtx && info.device_count > 0 {
        let _ = super::cuda_exec::cuda_kernel_loaded();
        let _ = super::cuda_exec::ensure_cuda_weights_cached(w);
    } else if info.backend == GpuBackendKind::VulkanSpirv && info.device_count > 0 {
        let _ = super::vulkan_exec::vulkan_shader_validated();
        let _ = super::vulkan_exec::ensure_vulkan_weights_cached(w);
    }
    ternary_matvec_slice_cpu(w, x, out, rows, cols, 0);
    set_active_dispatch_backend(GpuBackendKind::CpuSimd);
    GpuBackendKind::CpuSimd
}
