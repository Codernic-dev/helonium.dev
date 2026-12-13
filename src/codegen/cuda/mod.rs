// SPDX-License-Identifier: Apache-2.0

pub mod ptx_emit;
pub mod ptx_ternary;
pub mod ptx_validate;

use crate::ir::{lower_to_gpu_ir, GpuKernelFlavor, IrModule};
pub use ptx_validate::{validate_ptx_text, PtxSummary};

pub fn emit_cuda_ptx_module(ir: &IrModule) -> Result<Vec<u8>, String> {
    let gpu = lower_to_gpu_ir(ir)?;
    let mut out = String::with_capacity(2048);
    out.push_str("// Helonium CUDA PTX Compute Module\n");
    out.push_str(".version 8.0\n.target sm_70\n.address_size 64\n\n");
    for kernel in &gpu.kernels {
        match kernel.flavor {
            GpuKernelFlavor::BitNetTernaryMatVec => {
                out.push_str(&ptx_ternary::emit_ptx_ternary_kernel(&kernel.name));
            }
            GpuKernelFlavor::GenericSimt => {
                out.push_str(&ptx_emit::emit_ptx_kernel(kernel));
            }
        }
    }
    Ok(out.into_bytes())
}
