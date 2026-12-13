// SPDX-License-Identifier: Apache-2.0

use super::writer::align_up;

const FAT_MAGIC: u32 = 0xCAFE_BABE;
const CPU_TYPE_X86_64: u32 = 0x0100_0007;
const CPU_SUBTYPE_X86_64_ALL: u32 = 3;
const CPU_TYPE_ARM64: u32 = 0x0100_000C;
const CPU_SUBTYPE_ARM64_ALL: u32 = 0;
const PAGE_ALIGN_BITS: u32 = 14; // 16 KiB (0x4000) Apple Silicon alignment
const PAGE_ALIGN_BYTES: usize = 1 << PAGE_ALIGN_BITS;

fn push_fat_arch(
    out: &mut Vec<u8>,
    cputype: u32,
    cpusubtype: u32,
    offset: u32,
    size: u32,
    align: u32,
) {
    out.extend_from_slice(&cputype.to_be_bytes());
    out.extend_from_slice(&cpusubtype.to_be_bytes());
    out.extend_from_slice(&offset.to_be_bytes());
    out.extend_from_slice(&size.to_be_bytes());
    out.extend_from_slice(&align.to_be_bytes());
}

pub fn emit_macho_universal(arm64_bytes: &[u8], x64_bytes: &[u8]) -> Result<Vec<u8>, String> {
    if arm64_bytes.len() < 32 || x64_bytes.len() < 32 {
        return Err("invalid Mach-O slice for universal binary".to_string());
    }
    let off_arm64 = PAGE_ALIGN_BYTES;
    let off_x64 = align_up(off_arm64 + arm64_bytes.len(), PAGE_ALIGN_BYTES);
    let total = off_x64 + x64_bytes.len();
    let mut out = Vec::with_capacity(total);
    out.extend_from_slice(&FAT_MAGIC.to_be_bytes());
    out.extend_from_slice(&2u32.to_be_bytes());
    push_fat_arch(
        &mut out, CPU_TYPE_ARM64, CPU_SUBTYPE_ARM64_ALL,
        off_arm64 as u32, arm64_bytes.len() as u32, PAGE_ALIGN_BITS,
    );
    push_fat_arch(
        &mut out, CPU_TYPE_X86_64, CPU_SUBTYPE_X86_64_ALL,
        off_x64 as u32, x64_bytes.len() as u32, PAGE_ALIGN_BITS,
    );
    out.resize(off_arm64, 0);
    out.extend_from_slice(arm64_bytes);
    out.resize(off_x64, 0);
    out.extend_from_slice(x64_bytes);
    Ok(out)
}
