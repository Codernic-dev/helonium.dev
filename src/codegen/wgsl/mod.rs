// SPDX-License-Identifier: Apache-2.0

pub mod wgsl_emit;
pub mod wgsl_ternary;
pub mod wgsl_validate;

use crate::ir::{lower_to_gpu_ir, GpuKernelFlavor, IrModule};
pub use wgsl_validate::{validate_wgsl_text, WgslSummary};

pub fn emit_wgsl_module(ir: &IrModule) -> Result<Vec<u8>, String> {
    let gpu = lower_to_gpu_ir(ir)?;
    let mut out = String::with_capacity(2048);
    out.push_str("// Helonium WebGPU WGSL Compute Module\n\n");
    for (idx, kernel) in gpu.kernels.iter().enumerate() {
        match kernel.flavor {
            GpuKernelFlavor::BitNetTernaryMatVec => {
                out.push_str(&wgsl_ternary::emit_wgsl_ternary_kernel(&kernel.name, idx * 8));
            }
            GpuKernelFlavor::GenericSimt => {
                out.push_str(&wgsl_emit::emit_wgsl_kernel(kernel, idx * 8));
            }
        }
    }
    Ok(out.into_bytes())
}
