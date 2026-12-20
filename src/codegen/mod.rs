// SPDX-License-Identifier: Apache-2.0

pub mod arm64;
pub mod cuda;
pub mod debug;
pub mod elf;
pub(crate) mod f32_match;
pub mod host_cache;
pub mod host_profile;
pub mod jit;
pub mod macho;
pub mod metal;
pub(crate) mod minmax_match;
pub mod os_abi;
pub mod pe;
pub mod rt_guard;
pub mod shared_lib;
pub(crate) mod simd_map_match;
pub(crate) mod simd_select_match;
pub(crate) mod simd_unary_fma_match;
pub mod spirv;
pub mod ui;
pub mod wasm32;
pub mod wgsl;
pub mod x86_64;

use crate::ir::IrModule;

#[derive(Copy, Clone, Debug, PartialEq, Eq)]
pub enum Target {
    MacosArm64,
    MacosX64,
    MacosUniversal,
    LinuxX64,
    LinuxArm64,
    WindowsX64,
    Wasm32Wasi,
    Wasm32Web,
    SpirvCompute,
    MetalCompute,
    CudaPtx,
    WgslCompute,
}

impl Target {
    pub fn host() -> Self {
        match (std::env::consts::OS, std::env::consts::ARCH) {
            ("macos", "aarch64") => Target::MacosArm64,
            ("macos", "x86_64") => Target::MacosX64,
            ("linux", "aarch64") => Target::LinuxArm64,
            ("linux", _) => Target::LinuxX64,
            ("windows", _) => Target::WindowsX64,
            _ => Target::LinuxX64,
        }
    }

    pub fn parse(s: &str) -> Option<Self> {
        match s {
            "macos-arm64" | "darwin-arm64" | "aarch64-apple-darwin" => Some(Target::MacosArm64),
            "macos-x64" | "darwin-x64" | "x86_64-apple-darwin" => Some(Target::MacosX64),
            "macos-universal" | "darwin-universal" => Some(Target::MacosUniversal),
            "linux-x64" | "x86_64-unknown-linux-gnu" => Some(Target::LinuxX64),
            "linux-arm64" | "aarch64-unknown-linux-gnu" => Some(Target::LinuxArm64),
            "windows-x64" | "win64" | "x86_64-pc-windows-msvc" => Some(Target::WindowsX64),
            "wasm32" | "wasm32-wasi" | "wasm32-wasip1" | "wasm32-wasip2" => Some(Target::Wasm32Wasi),
            "wasm32-web" => Some(Target::Wasm32Web),
            "spirv" | "spirv-compute" | "spv" => Some(Target::SpirvCompute),
            "metal" | "metal-compute" | "msl" => Some(Target::MetalCompute),
            "cuda" | "cuda-ptx" | "ptx" => Some(Target::CudaPtx),
            "wgsl" | "webgpu" => Some(Target::WgslCompute),
            _ => None,
        }
    }

    pub fn name(self) -> &'static str {
        match self {
            Target::MacosArm64 => "macos-arm64",
            Target::MacosX64 => "macos-x64",
            Target::MacosUniversal => "macos-universal",
            Target::LinuxX64 => "linux-x64",
            Target::LinuxArm64 => "linux-arm64",
            Target::WindowsX64 => "windows-x64",
            Target::Wasm32Wasi => "wasm32-wasi",
            Target::Wasm32Web => "wasm32-web",
            Target::SpirvCompute => "spirv",
            Target::MetalCompute => "metal",
            Target::CudaPtx => "cuda-ptx",
            Target::WgslCompute => "wgsl",
        }
    }

    pub fn default_extension(self) -> &'static str {
        match self {
            Target::WindowsX64 => ".exe",
            Target::Wasm32Wasi | Target::Wasm32Web => ".wasm",
            Target::SpirvCompute => ".spv",
            Target::MetalCompute => ".metal",
            Target::CudaPtx => ".ptx",
            Target::WgslCompute => ".wgsl",
            _ => "",
        }
    }
}

fn emit_macos_native(ir: &IrModule, target: Target, debug: bool) -> Result<Vec<u8>, String> {
    let text_vaddr = macho::TEXT_VMADDR + macho::CODE_OFFSET as u64;
    match target {
        Target::MacosArm64 => {
            let (code, r) = arm64::compile_module_with_debug(ir, arm64::OsAbi::Macos, text_vaddr);
            let raw = macho::emit_macho64(&code, macho::CpuArch::Arm64);
            if debug { Ok(debug::attach_macho_debug_symbols_with_ranges(&raw, ir, macho::CODE_OFFSET, &r)) } else { Ok(raw) }
        }
        Target::MacosX64 => {
            let (code, r) = x86_64::compile_module_with_debug(ir, x86_64::OsAbi::Macos, text_vaddr, 0);
            let raw = macho::emit_macho64(&code, macho::CpuArch::X86_64);
            if debug { Ok(debug::attach_macho_debug_symbols_with_ranges(&raw, ir, macho::CODE_OFFSET, &r)) } else { Ok(raw) }
        }
        _ => {
            let a64 = emit_macos_native(ir, Target::MacosArm64, debug)?;
            let x64 = emit_macos_native(ir, Target::MacosX64, debug)?;
            macho::emit_macho_universal(&a64, &x64)
        }
    }
}

fn emit_native_target(ir: &IrModule, target: Target, debug: bool) -> Result<Vec<u8>, String> {
    match target {
        Target::MacosArm64 | Target::MacosX64 | Target::MacosUniversal => emit_macos_native(ir, target, debug),
        Target::LinuxArm64 => {
            let text_vaddr = elf::BASE_VADDR + elf::CODE_OFFSET as u64;
            let (code, r) = arm64::compile_module_with_debug(ir, arm64::OsAbi::Linux, text_vaddr);
            let raw = elf::emit_elf64(&code, elf::ElfArch::Arm64);
            if debug { Ok(debug::attach_elf_debug_symbols_with_ranges(&raw, ir, elf::CODE_OFFSET, &r)) } else { Ok(raw) }
        }
        Target::LinuxX64 => {
            let text_vaddr = elf::BASE_VADDR + elf::CODE_OFFSET as u64;
            let (code, r) = x86_64::compile_module_with_debug(ir, x86_64::OsAbi::Linux, text_vaddr, 0);
            let raw = elf::emit_elf64(&code, elf::ElfArch::X86_64);
            if debug { Ok(debug::attach_elf_debug_symbols_with_ranges(&raw, ir, elf::CODE_OFFSET, &r)) } else { Ok(raw) }
        }
        Target::WindowsX64 => {
            let raw = pe::emit_pe64(ir);
            if debug { Ok(debug::attach_pe_debug_symbols(&raw, ir)) } else { Ok(raw) }
        }
        Target::Wasm32Wasi | Target::Wasm32Web => wasm32::emit_wasm_module(ir, target, debug),
        Target::SpirvCompute => spirv::emit_spirv_module(ir),
        Target::MetalCompute => metal::emit_metal_module(ir),
        Target::CudaPtx => cuda::emit_cuda_ptx_module(ir),
        Target::WgslCompute => wgsl::emit_wgsl_module(ir),
    }
}

pub fn emit_executable_with_opts(ir: &IrModule, target: Target, debug: bool) -> Result<Vec<u8>, String> {
    emit_executable_with_mode(ir, target, debug, None)
}

pub fn emit_executable_with_mode(
    ir: &IrModule,
    target: Target,
    debug: bool,
    hosted: Option<bool>,
) -> Result<Vec<u8>, String> {
    crate::ir::verify::verify_ir_module(ir)?;
    if target == Target::SpirvCompute { return spirv::emit_spirv_module(ir); }
    if target == Target::MetalCompute { return metal::emit_metal_module(ir); }
    if target == Target::CudaPtx { return cuda::emit_cuda_ptx_module(ir); }
    if target == Target::WgslCompute { return wgsl::emit_wgsl_module(ir); }
    if ir.main_func.is_none() && target != Target::Wasm32Web {
        return Err("cannot build executable: missing `fn main()` entry point".to_string());
    }
    if target == Target::Wasm32Wasi || target == Target::Wasm32Web {
        return wasm32::emit_wasm_module(ir, target, debug);
    }
    if ir.uses_rt {
        if hosted == Some(false) {
            rt_guard::validate_rt_ops(ir, target, false)?;
            return os_abi::emit_freestanding_binary(ir, target, debug);
        }
        if hosted.is_none() && os_abi::can_emit_freestanding_os(ir, target) {
            return os_abi::emit_freestanding_binary(ir, target, debug);
        }
        let profile = host_profile::select_host_profile(ir);
        match host_cache::find_host_template_for_profile(target, profile) {
            Ok(template) => {
                let blob = jit::emit_hosted_blob(ir, target)?;
                return jit::stitch_into_host_template(&template, &blob);
            }
            Err(tpl_err) if hosted.is_none() => {
                rt_guard::validate_rt_ops(ir, target, false)
                    .map_err(|e0810| format!("{e0810} ({tpl_err})"))?;
                return Err(tpl_err);
            }
            Err(tpl_err) => return Err(tpl_err),
        }
    }
    emit_native_target(ir, target, debug)
}

pub fn emit_executable(ir: &IrModule, target: Target) -> Result<Vec<u8>, String> {
    emit_executable_with_opts(ir, target, false)
}
