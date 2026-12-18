// SPDX-License-Identifier: Apache-2.0

use crate::codegen::macho;
use crate::codegen::{arm64, x86_64, Target};
use crate::ir::IrModule;

pub const SURGICAL_SLOT_CAPACITY: usize = 12 * 1024 * 1024;
pub const SURGICAL_MAGIC: [u8; 16] = [
    b'H', b'E', b'L', b'O', b'_', b'S', b'L', b'O', b'T', b'_', b'V', b'0', b'2', 0xde, 0xad, 0x42,
];
pub const OVERLAY_MAGIC: [u8; 16] = *b"HELO_OVLY_V01\xde\xad\x42";

pub fn emit_hosted_blob(ir: &IrModule, target: Target) -> Result<Vec<u8>, String> {
    crate::ir::verify::verify_ir_module(ir)?;
    if ir.main_func.is_none() {
        return Err("cannot run/build module: missing `fn main()` entry point".to_string());
    }
    let blob = match target {
        Target::MacosArm64 | Target::LinuxArm64 => arm64::compile_hosted_module(ir),
        Target::MacosX64 => x86_64::compile_hosted_module(ir, x86_64::OsAbi::Macos),
        Target::LinuxX64 => x86_64::compile_hosted_module(ir, x86_64::OsAbi::Linux),
        Target::WindowsX64 => x86_64::compile_hosted_module(ir, x86_64::OsAbi::Windows),
        Target::Wasm32Wasi | Target::Wasm32Web | Target::SpirvCompute | Target::MetalCompute
        | Target::CudaPtx | Target::WgslCompute | Target::MacosUniversal => {
            return Err("target does not use hosted native stitching".to_string());
        }
    };
    Ok(blob)
}

pub fn stitch_into_host_template(template: &[u8], blob: &[u8]) -> Result<Vec<u8>, String> {
    if let Some(slot_pos) = find_magic_offset(template) {
        if 24 + blob.len() >= SURGICAL_SLOT_CAPACITY {
            return Err(format!(
                "compiled module ({} bytes) exceeds surgical host slot capacity ({} bytes)",
                blob.len(),
                SURGICAL_SLOT_CAPACITY - 24
            ));
        }
        let mut out = template.to_vec();
        let mod_start = slot_pos + 16;
        let mod_end = slot_pos + 24 + blob.len();
        out[slot_pos + 16..slot_pos + 24].copy_from_slice(&(blob.len() as u64).to_le_bytes());
        out[slot_pos + 24..mod_end].copy_from_slice(blob);
        macho::resign_macho_modified_range(&mut out, mod_start, mod_end)?;
        return Ok(out);
    }
    let mut out = Vec::with_capacity(template.len() + blob.len() + 24);
    out.extend_from_slice(template);
    out.extend_from_slice(blob);
    out.extend_from_slice(&(blob.len() as u64).to_le_bytes());
    out.extend_from_slice(&OVERLAY_MAGIC);
    Ok(out)
}

fn find_magic_offset(haystack: &[u8]) -> Option<usize> {
    const XOR_MAGIC: [u8; 16] = [
        b'H' ^ 0x5a,
        b'E' ^ 0x5a,
        b'L' ^ 0x5a,
        b'O' ^ 0x5a,
        b'_' ^ 0x5a,
        b'S' ^ 0x5a,
        b'L' ^ 0x5a,
        b'O' ^ 0x5a,
        b'T' ^ 0x5a,
        b'_' ^ 0x5a,
        b'V' ^ 0x5a,
        b'0' ^ 0x5a,
        b'2' ^ 0x5a,
        0xde ^ 0x5a,
        0xad ^ 0x5a,
        0x42 ^ 0x5a,
    ];
    let magic: [u8; 16] = std::array::from_fn(|k| std::hint::black_box(XOR_MAGIC[k]) ^ 0x5a);
    let first = magic[0];
    let mut i = 0usize;
    let end = haystack.len().saturating_sub(SURGICAL_SLOT_CAPACITY);
    while i <= end {
        if haystack[i] == first && haystack[i..i + 16] == magic {
            return Some(i);
        }
        i += 1;
    }
    None
}
