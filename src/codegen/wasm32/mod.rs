// SPDX-License-Identifier: Apache-2.0

pub mod func_emit;
pub mod imports_exports;
pub mod inst_calls;
pub mod inst_emit;
pub mod leb128;
pub mod sections;
pub mod vm_exec;
pub mod vm_interpreter;
pub mod vm_ops;
pub mod vm_parser;
pub mod vm_skip;
pub mod web_loader;

use crate::codegen::Target;
use crate::ir::{Inst, IrModule};
use imports_exports::{
    build_wasi_imports, build_web_imports, emit_export_section, emit_import_section, register_sig,
    WasmFuncSig,
};
use leb128::{write_i32_leb128, write_u32_leb128};
use sections::{
    emit_func_type, emit_global_mut_i32, emit_global_mut_i64, emit_memory_section, emit_section,
    SEC_CODE, SEC_DATA, SEC_FUNC, SEC_GLOBAL, SEC_TYPE, VAL_I64,
};

pub use vm_exec::{validate_and_run_wasm, WasmRunOutcome};
pub use web_loader::generate_web_mjs_loader;

pub const RODATA_START: u32 = 1024;
pub const STACK_START: i32 = 131072;
pub const HEAP_START: i32 = 196608;

pub fn emit_wasm_module(ir: &IrModule, target: Target, _debug: bool) -> Result<Vec<u8>, String> {
    let mut out = vec![0x00, 0x61, 0x73, 0x6D, 0x01, 0x00, 0x00, 0x00];
    let mut types = Vec::<WasmFuncSig>::with_capacity(16);
    let imports = if target == Target::Wasm32Wasi {
        build_wasi_imports(&mut types)
    } else {
        build_web_imports(&mut types)
    };

    let (fn_type_indices, fn_has_ret) = build_function_signatures(ir, &mut types);
    let (str_offsets, data_bytes) = build_data_rodata(&ir.strings);
    let max_fid = ir.funcs.iter().map(|f| f.id.0).max().unwrap_or(0) as usize;
    let mut func_idx_map = vec![0u32; max_fid + 1];
    for (i, f) in ir.funcs.iter().enumerate() {
        func_idx_map[f.id.0 as usize] = (imports.len() + i) as u32;
    }

    emit_type_section(&types, &mut out);
    emit_import_section(&imports, &mut out);
    emit_func_section(&fn_type_indices, &mut out);
    emit_memory_section(4, &mut out);
    emit_globals_section(&mut out);
    emit_exports(ir, target, imports.len() as u32, &mut out);
    emit_code_section(ir, target, &str_offsets, &func_idx_map, &fn_has_ret, &mut out);
    emit_data_section(&data_bytes, &mut out);
    Ok(out)
}

fn build_function_signatures(
    ir: &IrModule,
    types: &mut Vec<WasmFuncSig>,
) -> (Vec<u32>, Vec<bool>) {
    let mut indices = Vec::with_capacity(ir.funcs.len());
    let mut has_ret = Vec::with_capacity(ir.funcs.len());
    for f in &ir.funcs {
        let ret = f.is_main
            || f.insts
                .iter()
                .any(|i| matches!(i, Inst::Ret { val: Some(_) } | Inst::RetPair { .. }));
        has_ret.push(ret);
        let params = vec![VAL_I64; f.param_count as usize];
        let results = if ret { vec![VAL_I64] } else { vec![] };
        indices.push(register_sig(types, params, results));
    }
    (indices, has_ret)
}

fn build_data_rodata(strings: &[Vec<u8>]) -> (Vec<u32>, Vec<u8>) {
    let mut offsets = Vec::with_capacity(strings.len());
    let mut data = Vec::with_capacity(strings.iter().map(|s| s.len()).sum::<usize>() + 32);
    let mut cur = RODATA_START;
    for s in strings {
        offsets.push(cur);
        data.extend_from_slice(s);
        cur += s.len() as u32;
    }
    (offsets, data)
}

fn emit_type_section(types: &[WasmFuncSig], out: &mut Vec<u8>) {
    let mut payload = Vec::with_capacity(types.len() * 16);
    write_u32_leb128(types.len() as u32, &mut payload);
    for sig in types {
        emit_func_type(&sig.params, &sig.results, &mut payload);
    }
    emit_section(SEC_TYPE, &payload, out);
}

fn emit_func_section(type_indices: &[u32], out: &mut Vec<u8>) {
    let mut payload = Vec::with_capacity(type_indices.len() * 4);
    write_u32_leb128(type_indices.len() as u32, &mut payload);
    for &idx in type_indices {
        write_u32_leb128(idx, &mut payload);
    }
    emit_section(SEC_FUNC, &payload, out);
}

fn emit_globals_section(out: &mut Vec<u8>) {
    let mut payload = Vec::with_capacity(32);
    write_u32_leb128(3, &mut payload);
    emit_global_mut_i32(STACK_START, &mut payload);
    emit_global_mut_i32(HEAP_START, &mut payload);
    emit_global_mut_i64(0, &mut payload);
    emit_section(SEC_GLOBAL, &payload, out);
}

fn emit_exports(ir: &IrModule, target: Target, import_count: u32, out: &mut Vec<u8>) {
    let mut exports = Vec::with_capacity(ir.funcs.len() + 3);
    exports.push(("memory", 0x02, 0));
    for (i, f) in ir.funcs.iter().enumerate() {
        let f_idx = import_count + i as u32;
        if f.is_main {
            if target == Target::Wasm32Wasi {
                exports.push(("_start", 0x00, f_idx));
            }
            exports.push(("main", 0x00, f_idx));
        } else if !f.name.starts_with('_') && !f.name.contains("::") {
            exports.push((f.name.as_str(), 0x00, f_idx));
        }
    }
    emit_export_section(&exports, out);
}

fn emit_code_section(
    ir: &IrModule,
    target: Target,
    str_offsets: &[u32],
    func_idx_map: &[u32],
    fn_has_ret: &[bool],
    out: &mut Vec<u8>,
) {
    let mut payload = Vec::with_capacity(ir.funcs.len() * 128);
    write_u32_leb128(ir.funcs.len() as u32, &mut payload);
    let web_indices: Vec<u32> = (0..10).collect();
    let import_indices = (0, 1, web_indices.as_slice());
    for (i, f) in ir.funcs.iter().enumerate() {
        func_emit::emit_func_body(
            f,
            target,
            str_offsets,
            func_idx_map,
            import_indices,
            fn_has_ret[i],
            &mut payload,
        );
    }
    emit_section(SEC_CODE, &payload, out);
}

fn emit_data_section(data: &[u8], out: &mut Vec<u8>) {
    if data.is_empty() {
        return;
    }
    let mut payload = Vec::with_capacity(data.len() + 16);
    write_u32_leb128(1, &mut payload);
    payload.push(0x00);
    payload.push(0x41);
    write_i32_leb128(RODATA_START as i32, &mut payload);
    payload.push(0x0B);
    write_u32_leb128(data.len() as u32, &mut payload);
    payload.extend_from_slice(data);
    emit_section(SEC_DATA, &payload, out);
}
