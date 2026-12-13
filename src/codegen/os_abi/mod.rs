// SPDX-License-Identifier: Apache-2.0

pub mod arm64_bytes_ext;
pub mod arm64_bytes_io;
pub mod arm64_cli_bytes;
pub mod arm64_ops;
pub mod arm64_str_fs;
pub mod arm64_vec;
pub mod capability;
pub mod linux_arm64_rt;
pub mod linux_x64_cli_bytes;
pub mod linux_x64_ops;
pub mod linux_x64_rt;
pub mod linux_x64_vec;
pub mod macos_x64_rt;
pub mod windows_x64_rt;

pub use capability::can_emit_freestanding_os;
use crate::codegen::{elf, macho, Target};
use crate::ir::IrModule;

fn emit_macos_freestanding(ir: &IrModule, target: Target, debug: bool) -> Result<Vec<u8>, String> {
    let mac_vaddr = macho::TEXT_VMADDR + macho::CODE_OFFSET as u64;
    match target {
        Target::MacosArm64 => {
            let (c, e, r) = linux_arm64_rt::compile_freestanding_arm64_with_debug(ir, mac_vaddr, true);
            let raw = macho::emit_macho64_with_entry(&c, macho::CpuArch::Arm64, e, 0x800_0000);
            Ok(if debug { crate::codegen::debug::attach_macho_debug_symbols_with_ranges(&raw, ir, macho::CODE_OFFSET, &r) } else { raw })
        }
        Target::MacosX64 => {
            let (c, e, r) = macos_x64_rt::compile_freestanding_macos_x64_with_debug(ir, mac_vaddr);
            let raw = macho::emit_macho64_with_entry(&c, macho::CpuArch::X86_64, e, 0x800_0000);
            Ok(if debug { crate::codegen::debug::attach_macho_debug_symbols_with_ranges(&raw, ir, macho::CODE_OFFSET, &r) } else { raw })
        }
        _ => {
            let a64 = emit_macos_freestanding(ir, Target::MacosArm64, debug)?;
            let x64 = emit_macos_freestanding(ir, Target::MacosX64, debug)?;
            macho::emit_macho_universal(&a64, &x64)
        }
    }
}

pub fn emit_freestanding_binary(ir: &IrModule, target: Target, debug: bool) -> Result<Vec<u8>, String> {
    if ir.main_func.is_none() {
        return Err("cannot build freestanding executable: missing `fn main()`".to_string());
    }
    let elf_vaddr = elf::BASE_VADDR + elf::CODE_OFFSET as u64;
    match target {
        Target::LinuxX64 => {
            let (c, _e, r) = linux_x64_rt::compile_freestanding_linux_x64_with_debug(ir, elf_vaddr);
            let raw = elf::emit_elf64_with_entry(&c, elf::ElfArch::X86_64, _e, 0x800_0000);
            Ok(if debug { crate::codegen::debug::attach_elf_debug_symbols_with_ranges(&raw, ir, elf::CODE_OFFSET, &r) } else { raw })
        }
        Target::LinuxArm64 => {
            let (c, e, r) = linux_arm64_rt::compile_freestanding_arm64_with_debug(ir, elf_vaddr, false);
            let raw = elf::emit_elf64_with_entry(&c, elf::ElfArch::Arm64, e, 0x800_0000);
            Ok(if debug { crate::codegen::debug::attach_elf_debug_symbols_with_ranges(&raw, ir, elf::CODE_OFFSET, &r) } else { raw })
        }
        Target::MacosArm64 | Target::MacosX64 | Target::MacosUniversal => emit_macos_freestanding(ir, target, debug),
        Target::WindowsX64 => Ok(windows_x64_rt::emit_freestanding_windows_x64(ir)),
        _ => Err(format!("unsupported freestanding target `{}`", target.name())),
    }
}

pub fn emit_freestanding_elf(ir: &IrModule, target: Target, debug: bool) -> Result<Vec<u8>, String> {
    emit_freestanding_binary(ir, target, debug)
}
