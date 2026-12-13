// SPDX-License-Identifier: Apache-2.0

/// Standalone zero-linker ELF64 executable emitter for `linux-x64` and `linux-arm64`.
/// Uses 64KB (`0x10000`) segment alignment so binaries run natively on both 4KB-page
/// and 16KB/64KB-page Linux kernels (x86_64, Raspberry Pi 5, Apple Silicon Asahi, Ampere).
pub const BASE_VADDR: u64 = 0x0040_0000;
pub const CODE_OFFSET: usize = 120; // 64B Elf64_Ehdr + 56B Elf64_Phdr

#[derive(Copy, Clone, Debug, PartialEq, Eq)]
pub enum ElfArch {
    X86_64,
    Arm64,
}

fn emit_elf64_ehdr(e_machine: u16, entry_vaddr: u64, out: &mut Vec<u8>) {
    out.extend_from_slice(&[
        0x7f, b'E', b'L', b'F', // Magic
        2,                      // EI_CLASS = ELFCLASS64
        1,                      // EI_DATA  = ELFDATA2LSB (little endian)
        1,                      // EI_VERSION = EV_CURRENT
        0,                      // EI_OSABI = ELFOSABI_SYSV
        0, 0, 0, 0, 0, 0, 0, 0, // Padding
    ]);
    out.extend_from_slice(&2u16.to_le_bytes()); // e_type = ET_EXEC
    out.extend_from_slice(&e_machine.to_le_bytes());
    out.extend_from_slice(&1u32.to_le_bytes()); // e_version = EV_CURRENT
    out.extend_from_slice(&entry_vaddr.to_le_bytes());
    out.extend_from_slice(&64u64.to_le_bytes()); // e_phoff = 64
    out.extend_from_slice(&0u64.to_le_bytes()); // e_shoff = 0
    out.extend_from_slice(&0u32.to_le_bytes()); // e_flags
    out.extend_from_slice(&64u16.to_le_bytes()); // e_ehsize = 64
    out.extend_from_slice(&56u16.to_le_bytes()); // e_phentsize = 56
    out.extend_from_slice(&1u16.to_le_bytes()); // e_phnum = 1
    out.extend_from_slice(&0u16.to_le_bytes()); // e_shentsize
    out.extend_from_slice(&0u16.to_le_bytes()); // e_shnum
    out.extend_from_slice(&0u16.to_le_bytes()); // e_shstrndx
}

fn emit_elf64_phdr(total_size: usize, bss_size: usize, out: &mut Vec<u8>) {
    let filesz = total_size as u64;
    let memsz = filesz + bss_size as u64;
    out.extend_from_slice(&1u32.to_le_bytes()); // p_type = PT_LOAD
    out.extend_from_slice(&7u32.to_le_bytes()); // p_flags = PF_R | PF_W | PF_X
    out.extend_from_slice(&0u64.to_le_bytes()); // p_offset = 0
    out.extend_from_slice(&BASE_VADDR.to_le_bytes());
    out.extend_from_slice(&BASE_VADDR.to_le_bytes());
    out.extend_from_slice(&filesz.to_le_bytes());
    out.extend_from_slice(&memsz.to_le_bytes());
    out.extend_from_slice(&0x10000u64.to_le_bytes()); // p_align = 64 KiB
}

pub fn emit_elf64_with_entry(
    code_and_rodata: &[u8],
    arch: ElfArch,
    entry_offset: usize,
    bss_size: usize,
) -> Vec<u8> {
    let total_size = CODE_OFFSET + code_and_rodata.len();
    let entry_vaddr = BASE_VADDR + (CODE_OFFSET + entry_offset) as u64;
    let e_machine: u16 = match arch {
        ElfArch::X86_64 => 62, // EM_X86_64
        ElfArch::Arm64 => 183, // EM_AARCH64
    };

    let mut out = Vec::with_capacity(total_size);
    emit_elf64_ehdr(e_machine, entry_vaddr, &mut out);
    emit_elf64_phdr(total_size, bss_size, &mut out);
    debug_assert_eq!(out.len(), CODE_OFFSET);
    out.extend_from_slice(code_and_rodata);
    out
}

pub fn emit_elf64(code_and_rodata: &[u8], arch: ElfArch) -> Vec<u8> {
    emit_elf64_with_entry(code_and_rodata, arch, 0, 0x10_0000)
}
