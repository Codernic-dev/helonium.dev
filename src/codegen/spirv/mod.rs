// SPDX-License-Identifier: Apache-2.0

pub mod body_emit;
pub mod ternary_emit;
pub mod types_decls;
pub mod words;

use crate::ir::{lower_to_gpu_ir, IrModule};
use body_emit::emit_spirv_function;
use types_decls::emit_spirv_preamble;
use words::SpirvBuilder;

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SpirvSummary {
    pub magic: u32,
    pub version: u32,
    pub bound: u32,
    pub entry_points: Vec<String>,
    pub function_count: usize,
    pub instruction_count: usize,
}

pub fn emit_standalone_ternary_spirv() -> Vec<u8> {
    let mod_desc = IrModule {
        funcs: vec![crate::ir::IrFunc {
            id: crate::sema::FuncId(0),
            name: "helo_bitnet_gemv".to_string(),
            is_main: false,
            param_count: 0,
            param_kinds: vec![],
            vreg_count: 0,
            label_count: 0,
            local_stack_bytes: 0,
            src_file: String::new(),
            src_line: 0,
            insts: vec![],
        }],
        strings: vec![],
        main_func: None,
        uses_rt: false,
    };
    let mut b = SpirvBuilder::new();
    let fn_id = b.alloc_id();
    let t = emit_spirv_preamble(&mut b, &[fn_id], &mod_desc);
    ternary_emit::emit_spirv_ternary_fn(&mut b, &t, fn_id);
    b.finish_to_bytes()
}

pub fn emit_spirv_module(ir: &IrModule) -> Result<Vec<u8>, String> {
    let gpu = lower_to_gpu_ir(ir)?;
    let mut b = SpirvBuilder::new();
    let fn_ids: Vec<u32> = (0..gpu.kernels.len()).map(|_| b.alloc_id()).collect();
    let types = emit_spirv_preamble(&mut b, &fn_ids, ir);
    for (i, k) in gpu.kernels.iter().enumerate() {
        emit_spirv_function(&mut b, &types, fn_ids[i], k);
    }
    Ok(b.finish_to_bytes())
}

pub fn validate_spirv_binary(bytes: &[u8]) -> Result<SpirvSummary, String> {
    if bytes.len() < 20 || !bytes.len().is_multiple_of(4) {
        return Err("invalid binary length or 4-byte word alignment".to_string());
    }
    let magic = u32::from_le_bytes(bytes[0..4].try_into().unwrap_or([0; 4]));
    if magic != 0x07230203 {
        return Err(format!("invalid SPIR-V magic 0x{magic:08x}"));
    }
    let version = u32::from_le_bytes(bytes[4..8].try_into().unwrap_or([0; 4]));
    let bound = u32::from_le_bytes(bytes[12..16].try_into().unwrap_or([0; 4]));
    validate_spirv_instructions(bytes, magic, version, bound)
}

fn validate_spirv_instructions(
    bytes: &[u8],
    magic: u32,
    version: u32,
    bound: u32,
) -> Result<SpirvSummary, String> {
    let (mut word_idx, total_words) = (5usize, bytes.len() / 4);
    let (mut entry_points, mut function_count, mut instruction_count) = (Vec::new(), 0, 0);
    let (mut in_function, mut seen_types) = (false, false);

    while word_idx < total_words {
        let off = word_idx * 4;
        let word0 = u32::from_le_bytes(bytes[off..off + 4].try_into().unwrap_or([0; 4]));
        let (word_count, opcode) = ((word0 >> 16) as usize, (word0 & 0xFFFF) as u16);
        if word_count == 0 || word_idx + word_count > total_words {
            return Err("truncated instruction stream".to_string());
        }
        check_instruction_bounds(bytes, word_idx, word_count, opcode, bound)?;
        check_section_order(opcode, in_function, &mut seen_types)?;
        match opcode {
            15 => parse_entry_point_name(bytes, word_idx, word_count, &mut entry_points)?,
            54 => { in_function = true; function_count += 1; }
            56 => { in_function = false; }
            _ => {}
        }
        instruction_count += 1;
        word_idx += word_count;
    }
    if in_function { return Err("unbalanced OpFunction/OpFunctionEnd block".to_string()); }
    Ok(SpirvSummary { magic, version, bound, entry_points, function_count, instruction_count })
}

fn check_section_order(opcode: u16, in_function: bool, seen_types: &mut bool) -> Result<(), String> {
    if matches!(opcode, 15 | 16) && *seen_types {
        return Err("SPIR-V layout violation: OpEntryPoint/OpExecutionMode after types".to_string());
    }
    if opcode == 43 && in_function {
        return Err("SPIR-V layout violation: OpConstant inside OpFunction".to_string());
    }
    if matches!(opcode, 19..=43) { *seen_types = true; }
    Ok(())
}

fn check_instruction_bounds(
    bytes: &[u8],
    word_idx: usize,
    word_count: usize,
    opcode: u16,
    bound: u32,
) -> Result<(), String> {
    let chk = |val: u32| -> Result<(), String> {
        if val >= bound { Err(format!("ID {val} exceeds bound {bound}")) } else { Ok(()) }
    };
    let w = |i: usize| -> u32 {
        let off = (word_idx + i) * 4;
        u32::from_le_bytes(bytes[off..off + 4].try_into().unwrap_or([0; 4]))
    };
    match opcode {
        14 | 17 | 253 | 56 => Ok(()),
        16 | 19..=22 | 71 | 72 => chk(w(1)),
        23 | 29 => { chk(w(1))?; chk(w(2)) }
        32 | 59 => { chk(w(1))?; chk(w(3)) }
        43 | 54 | 247 => { chk(w(1))?; chk(w(2)) }
        15 => { chk(w(2))?; chk(w(word_count - 1)) }
        _ => { for i in 1..word_count { chk(w(i))?; } Ok(()) }
    }
}

fn parse_entry_point_name(
    bytes: &[u8],
    word_idx: usize,
    word_count: usize,
    entry_points: &mut Vec<String>,
) -> Result<(), String> {
    if word_count < 4 { return Err("OpEntryPoint too short".to_string()); }
    let str_bytes = &bytes[(word_idx + 3) * 4..((word_idx + word_count - 1) * 4)];
    let end_pos = str_bytes.iter().position(|&b| b == 0).unwrap_or(str_bytes.len());
    entry_points.push(String::from_utf8_lossy(&str_bytes[..end_pos]).to_string());
    Ok(())
}
