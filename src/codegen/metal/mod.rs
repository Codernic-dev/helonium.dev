// SPDX-License-Identifier: Apache-2.0

pub mod msl_emit;
pub mod msl_ternary;

use crate::ir::{lower_to_gpu_ir, GpuKernelFlavor, IrModule};
use msl_emit::emit_metal_kernel;

pub fn emit_metal_module(ir: &IrModule) -> Result<Vec<u8>, String> {
    let gpu = lower_to_gpu_ir(ir)?;
    let mut out = String::with_capacity(1024);
    out.push_str("#include <metal_stdlib>\nusing namespace metal;\n\n");
    for kernel in &gpu.kernels {
        match kernel.flavor {
            GpuKernelFlavor::BitNetTernaryMatVec => {
                out.push_str(&msl_ternary::emit_metal_ternary_kernel(&kernel.name, 0));
            }
            GpuKernelFlavor::GenericSimt => {
                out.push_str(&emit_metal_kernel(kernel, 0));
            }
        }
    }
    Ok(out.into_bytes())
}
