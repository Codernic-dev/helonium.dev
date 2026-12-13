// SPDX-License-Identifier: Apache-2.0

use super::leb128::write_u32_leb128;
use super::sections::{emit_section, emit_str, SEC_EXPORT, SEC_IMPORT, VAL_F64, VAL_I32, VAL_I64};

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct WasmFuncSig {
    pub params: Vec<u8>,
    pub results: Vec<u8>,
}

#[derive(Clone, Debug)]
pub struct ImportSpec {
    pub module: &'static str,
    pub name: &'static str,
    pub type_idx: u32,
}

pub fn build_wasi_imports(types: &mut Vec<WasmFuncSig>) -> Vec<ImportSpec> {
    let t_fd_write = register_sig(types, vec![VAL_I32, VAL_I32, VAL_I32, VAL_I32], vec![VAL_I32]);
    let t_proc_exit = register_sig(types, vec![VAL_I32], vec![]);
    vec![
        ImportSpec { module: "wasi_snapshot_preview1", name: "fd_write", type_idx: t_fd_write },
        ImportSpec { module: "wasi_snapshot_preview1", name: "proc_exit", type_idx: t_proc_exit },
    ]
}

pub fn build_web_imports(types: &mut Vec<WasmFuncSig>) -> Vec<ImportSpec> {
    let t_mount = register_sig(types, vec![VAL_I32, VAL_I32], vec![VAL_I64]);
    let t_el = register_sig(types, vec![VAL_I32, VAL_I32], vec![VAL_I64]);
    let t_set_text = register_sig(types, vec![VAL_I64, VAL_I32, VAL_I32], vec![]);
    let t_set_attr = register_sig(types, vec![VAL_I64, VAL_I32, VAL_I32, VAL_I32, VAL_I32], vec![]);
    let t_append = register_sig(types, vec![VAL_I64, VAL_I64], vec![]);
    let t_canvas_clear = register_sig(types, vec![VAL_I64], vec![]);
    let t_canvas_rect = register_sig(types, vec![VAL_I64, VAL_F64, VAL_F64, VAL_F64, VAL_F64], vec![]);
    let t_canvas_text = register_sig(types, vec![VAL_I64, VAL_I32, VAL_I32, VAL_F64, VAL_F64], vec![]);
    let t_log_str = register_sig(types, vec![VAL_I32, VAL_I32], vec![]);
    let t_log_i64 = register_sig(types, vec![VAL_I64], vec![]);

    vec![
        ImportSpec { module: "helo_ui", name: "mount", type_idx: t_mount },
        ImportSpec { module: "helo_ui", name: "el", type_idx: t_el },
        ImportSpec { module: "helo_ui", name: "set_text", type_idx: t_set_text },
        ImportSpec { module: "helo_ui", name: "set_attr", type_idx: t_set_attr },
        ImportSpec { module: "helo_ui", name: "append", type_idx: t_append },
        ImportSpec { module: "helo_ui", name: "canvas_clear", type_idx: t_canvas_clear },
        ImportSpec { module: "helo_ui", name: "canvas_rect", type_idx: t_canvas_rect },
        ImportSpec { module: "helo_ui", name: "canvas_text", type_idx: t_canvas_text },
        ImportSpec { module: "helo_ui", name: "log_str", type_idx: t_log_str },
        ImportSpec { module: "helo_ui", name: "log_i64", type_idx: t_log_i64 },
    ]
}

pub fn register_sig(types: &mut Vec<WasmFuncSig>, params: Vec<u8>, results: Vec<u8>) -> u32 {
    let sig = WasmFuncSig { params, results };
    if let Some(idx) = types.iter().position(|s| s == &sig) {
        return idx as u32;
    }
    let idx = types.len() as u32;
    types.push(sig);
    idx
}

pub fn emit_import_section(imports: &[ImportSpec], out: &mut Vec<u8>) {
    if imports.is_empty() { return; }
    let mut payload = Vec::with_capacity(imports.len() * 32);
    write_u32_leb128(imports.len() as u32, &mut payload);
    for imp in imports {
        emit_str(imp.module, &mut payload);
        emit_str(imp.name, &mut payload);
        payload.push(0x00);
        write_u32_leb128(imp.type_idx, &mut payload);
    }
    emit_section(SEC_IMPORT, &payload, out);
}

pub fn emit_export_section(exports: &[(&str, u8, u32)], out: &mut Vec<u8>) {
    let mut payload = Vec::with_capacity(exports.len() * 24);
    write_u32_leb128(exports.len() as u32, &mut payload);
    for &(name, kind, idx) in exports {
        emit_str(name, &mut payload);
        payload.push(kind);
        write_u32_leb128(idx, &mut payload);
    }
    emit_section(SEC_EXPORT, &payload, out);
}
