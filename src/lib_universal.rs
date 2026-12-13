// SPDX-License-Identifier: Apache-2.0

use std::path::Path;

use crate::codegen::{self, Target};
use crate::ir;
use crate::lib_project::{check_project_mode, resolve_port_abi};
use crate::loader::BuildMode;
use crate::rt::plugin_capsule::{ARCH_AARCH64, ARCH_X86_64};
use crate::rt::plugin_capsule_v3::{
    encode_hplug_v3, CapsuleSlice, UniversalCapsule, ARCH_WASM32, OS_LINUX, OS_MACOS, OS_WINDOWS,
    PAYLOAD_GPU_METAL, PAYLOAD_GPU_PTX, PAYLOAD_GPU_SPIRV, PAYLOAD_GPU_WGSL,
};
use crate::span::{Diagnostic, Span};
use crate::ProjectCompileError;

fn make_slice(kind: u8, os_mask: u8, bytes: Vec<u8>) -> CapsuleSlice {
    CapsuleSlice { kind, os_mask, blake3: crate::blake3::hash_bytes(&bytes), bytes }
}

fn emit_gpu_slices(ir_mod: &ir::IrModule, slices: &mut Vec<CapsuleSlice>) {
    let gpu_targets = [
        (Target::CudaPtx, PAYLOAD_GPU_PTX),
        (Target::SpirvCompute, PAYLOAD_GPU_SPIRV),
        (Target::MetalCompute, PAYLOAD_GPU_METAL),
        (Target::WgslCompute, PAYLOAD_GPU_WGSL),
    ];
    for (tgt, kind) in gpu_targets {
        if let Ok(bytes) = codegen::emit_executable_with_opts(ir_mod, tgt, false) {
            slices.push(make_slice(kind, 0, bytes));
        }
    }
}

pub fn build_universal_plugin_capsule(
    plugin_path: &Path,
    port_decl_project: Option<&Path>,
    port_name: Option<&str>,
    sign_seed: Option<&[u8; 32]>,
) -> Result<(Vec<u8>, String), ProjectCompileError> {
    let (project, _, mut ir_mod, _) = check_project_mode(plugin_path, BuildMode::Prod)?;
    let abi_hash = resolve_port_abi(port_decl_project, port_name, &project);
    let cap_mask = project.source_map.files.first().map_or(0x1F, |f| f.cap_mask);
    let has_kernels = project.ast.funcs.iter().any(|f| f.is_kernel);
    let mut slices = Vec::new();
    let wasm = codegen::wasm32::emit_wasm_module(&ir_mod, Target::Wasm32Wasi, false).map_err(|msg| {
        ProjectCompileError { source_map: project.source_map.clone(), diags: vec![Diagnostic::error("E0601", Span::new(0, 0), msg)] }
    })?;
    slices.push(make_slice(ARCH_WASM32, 0, wasm));
    if has_kernels {
        emit_gpu_slices(&ir_mod, &mut slices);
    }
    ir::fuel_pass::instrument_module_fuel(&mut ir_mod);
    let cpu_targets = [
        (Target::LinuxX64, ARCH_X86_64, OS_LINUX),
        (Target::LinuxArm64, ARCH_AARCH64, OS_LINUX),
        (Target::MacosArm64, ARCH_AARCH64, OS_MACOS),
        (Target::MacosX64, ARCH_X86_64, OS_MACOS),
        (Target::WindowsX64, ARCH_X86_64, OS_WINDOWS),
    ];
    for (tgt, arch, os) in cpu_targets {
        if let Ok(blob) = codegen::jit::emit_hosted_blob(&ir_mod, tgt) {
            slices.push(make_slice(arch, os, blob));
        }
    }
    let cap = UniversalCapsule { cap_mask, abi_hash, slices, pubkey: None };
    let bytes = encode_hplug_v3(&cap, sign_seed);
    let hex = crate::blake3::hash_hex(&bytes);
    Ok((bytes, hex))
}

pub fn compile_project_shared_lib(
    path: &Path,
    target: Target,
) -> Result<(crate::CompileArtifact, String), ProjectCompileError> {
    let t0 = std::time::Instant::now();
    let (project, mut timings, ir_mod, _) = check_project_mode(path, BuildMode::Prod)?;
    let t4 = std::time::Instant::now();
    let binary = codegen::shared_lib::emit_shared_library(&ir_mod, target).map_err(|msg| {
        ProjectCompileError { source_map: project.source_map, diags: vec![Diagnostic::error("E0601", Span::new(0, 0), msg)] }
    })?;
    timings.codegen = t4.elapsed();
    timings.total = t0.elapsed();
    Ok((crate::CompileArtifact { binary, ir: ir_mod, timings }, project.project_name))
}
