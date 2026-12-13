// SPDX-License-Identifier: Apache-2.0

pub mod elf_so;
pub mod macho_dylib;
pub mod pe_dll;

use crate::codegen::macho::headers::CpuArch;
use crate::codegen::Target;
use crate::ir::IrModule;

pub fn emit_shared_library(ir: &IrModule, target: Target) -> Result<Vec<u8>, String> {
    match target {
        Target::LinuxX64 => elf_so::emit_elf64_shared_lib(ir, false),
        Target::LinuxArm64 => elf_so::emit_elf64_shared_lib(ir, true),
        Target::MacosArm64 => macho_dylib::emit_macho_dylib(ir, CpuArch::Arm64),
        Target::MacosX64 => macho_dylib::emit_macho_dylib(ir, CpuArch::X86_64),
        Target::MacosUniversal => {
            let a64 = macho_dylib::emit_macho_dylib(ir, CpuArch::Arm64)?;
            let x64 = macho_dylib::emit_macho_dylib(ir, CpuArch::X86_64)?;
            crate::codegen::macho::emit_macho_universal(&a64, &x64)
        }
        Target::WindowsX64 => pe_dll::emit_pe64_dll(ir),
        _ => Err(format!("`--emit cdylib` is not supported for target `{}`", target.name())),
    }
}

pub fn append_sysv_x64_adapter(code: &mut Vec<u8>, target_off: usize) -> usize {
    while !code.len().is_multiple_of(16) { code.push(0x90); }
    let entry_off = code.len();
    code.extend_from_slice(&[0x49, 0x89, 0xc9, 0x49, 0x89, 0xd0, 0x48, 0x89, 0xf2, 0x48, 0x89, 0xf9, 0xe9]);
    let next_ip = code.len() + 4;
    let rel = (target_off as i64 - next_ip as i64) as i32;
    code.extend_from_slice(&rel.to_le_bytes());
    entry_off
}

pub fn shared_lib_extension(target: Target) -> &'static str {
    match target {
        Target::MacosArm64 | Target::MacosX64 | Target::MacosUniversal => ".dylib",
        Target::WindowsX64 => ".dll",
        _ => ".so",
    }
}
