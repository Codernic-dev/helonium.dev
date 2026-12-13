// SPDX-License-Identifier: Apache-2.0

use std::collections::BTreeSet;
use std::fmt::Write;
use super::sdk_types::{
    classify_type, compute_sdk_abi_hash, ffi_to_c, ffi_to_rust, ffi_to_ts, mangle_c_ident, FfiType,
};
use crate::ast::{Ast, StructDecl};
use crate::intern::Interner;
use crate::sdk::{compute_port_abi_hash, hex_encode};

#[derive(Default)]
struct NeededMarshals {
    bytes: bool, json: bool, option: bool, result: bool,
    c_options: BTreeSet<String>, c_results: BTreeSet<(String, String)>,
}

fn scan_ty(ty: &FfiType, m: &mut NeededMarshals) {
    match ty {
        FfiType::Bytes => m.bytes = true,
        FfiType::Json => m.json = true,
        FfiType::Option(inner) => {
            m.option = true;
            m.c_options.insert(mangle_c_ident(inner));
            scan_ty(inner, m);
        }
        FfiType::Result(ok, err) => {
            m.result = true;
            m.c_results.insert((ffi_to_c(ok), ffi_to_c(err)));
            scan_ty(ok, m);
            scan_ty(err, m);
        }
        FfiType::Vec(inner) => scan_ty(inner, m),
        _ => {}
    }
}

fn collect_marshals(ast: &Ast, interner: &Interner, fns: &[usize]) -> NeededMarshals {
    let mut m = NeededMarshals::default();
    for st in ast.structs.iter().filter(|s| s.repr_c || s.repr_packed) {
        for f in &st.fields { scan_ty(&classify_type(Some(f.ty), ast, interner), &mut m); }
    }
    for &idx in fns {
        let f = &ast.funcs[idx];
        scan_ty(&classify_type(f.ret_ty, ast, interner), &mut m);
        for p in &f.params { scan_ty(&classify_type(Some(p.ty), ast, interner), &mut m); }
    }
    m
}

fn get_export_indices(ast: &Ast, exported_fns: &[usize]) -> Vec<usize> {
    if !exported_fns.is_empty() {
        return exported_fns.to_vec();
    }
    let mut res = Vec::new();
    for (i, f) in ast.funcs.iter().enumerate() {
        if f.is_pub && f.impl_target.is_none() && f.impl_port.is_none() && !f.is_test {
            res.push(i);
        }
    }
    res
}

fn emit_c_struct(st: &StructDecl, ast: &Ast, interner: &Interner, s: &mut String) {
    let sname = interner.resolve(st.name);
    if st.repr_packed { let _ = writeln!(s, "#pragma pack(push, 1)"); }
    let _ = writeln!(s, "/* repr(C) */\ntypedef struct {{");
    for f in &st.fields {
        let _ = writeln!(s, "    {} {};", ffi_to_c(&classify_type(Some(f.ty), ast, interner)), interner.resolve(f.name));
    }
    let _ = writeln!(s, "}} {sname};");
    if st.repr_packed { let _ = writeln!(s, "#pragma pack(pop)"); }
    let _ = writeln!(s);
}

fn emit_c_header(pkg_name: &str, ast: &Ast, interner: &Interner, fns: &[usize], m: &NeededMarshals, abi_hash: &str) -> String {
    let macro_pkg = pkg_name.to_ascii_uppercase().replace('-', "_");
    let mut s = format!("#ifndef HELO_{macro_pkg}_H\n#define HELO_{macro_pkg}_H\n\n#include <stdint.h>\n#include <stdbool.h>\n\n#ifdef __cplusplus\nextern \"C\" {{\n#endif\n\n#define {macro_pkg}_SDK_ABI_HASH \"{abi_hash}\"\n");
    for p in &ast.ports {
        let pname = interner.resolve(p.name).to_ascii_uppercase();
        let _ = writeln!(s, "#define PORT_{pname}_ABI_HASH \"{}\"", hex_encode(&compute_port_abi_hash(p, ast, interner)));
    }
    if m.bytes { let _ = writeln!(s, "typedef struct {{ const uint8_t* ptr; uint64_t len; }} HeloBytes;"); }
    if m.json { let _ = writeln!(s, "typedef struct {{ const char* ptr; uint64_t len; }} HeloJson;"); }
    for st in ast.structs.iter().filter(|st| st.repr_c || st.repr_packed) { emit_c_struct(st, ast, interner, &mut s); }
    for inner in &m.c_options { let _ = writeln!(s, "typedef struct {{ bool is_some; {inner} value; }} HeloOption_{inner};"); }
    for (ok, err) in &m.c_results {
        let ok_id = ok.replace(' ', "_").replace('*', "ptr");
        let err_id = err.replace(' ', "_").replace('*', "ptr");
        let _ = writeln!(s, "typedef struct {{ bool is_ok; {ok} ok; {err} err; }} HeloResult_{ok_id}_{err_id};");
    }
    for &idx in fns {
        let f = &ast.funcs[idx];
        let ret = ffi_to_c(&classify_type(f.ret_ty, ast, interner));
        let ps: Vec<String> = f.params.iter().map(|p| format!("{} {}", ffi_to_c(&classify_type(Some(p.ty), ast, interner)), interner.resolve(p.name))).collect();
        let p_str = if ps.is_empty() { "void".into() } else { ps.join(", ") };
        let _ = writeln!(s, "{ret} {}({p_str});", interner.resolve(f.name));
    }
    let _ = writeln!(s, "\n#ifdef __cplusplus\n}}\n#endif\n\n#endif");
    s
}

fn emit_rust_marshals(m: &NeededMarshals, s: &mut String) {
    if m.bytes {
        s.push_str("#[repr(C)]\n#[derive(Copy, Clone, Debug)]\npub struct HeloBytes { pub ptr: *const u8, pub len: u64 }\n");
        s.push_str("impl HeloBytes {\n    /// # Safety\n    /// `ptr` must be valid for `len` bytes for the lifetime of the borrow.\n    pub unsafe fn as_slice(&self) -> &[u8] { if self.ptr.is_null() || self.len == 0 { &[] } else { core::slice::from_raw_parts(self.ptr, self.len as usize) } }\n}\n");
    }
    if m.json { s.push_str("#[repr(C)]\n#[derive(Copy, Clone, Debug)]\npub struct HeloJson { pub ptr: *const u8, pub len: u64 }\n"); }
    if m.option {
        s.push_str("#[repr(C)]\n#[derive(Copy, Clone, Debug)]\npub struct HeloOption<T> { pub is_some: bool, pub value: T }\n");
        s.push_str("impl<T> HeloOption<T> { pub fn into_option(self) -> Option<T> { if self.is_some { Some(self.value) } else { None } } }\n");
    }
    if m.result {
        s.push_str("#[repr(C)]\n#[derive(Copy, Clone, Debug)]\npub struct HeloResult<T, E> { pub is_ok: bool, pub ok: T, pub err: E }\n");
        s.push_str("impl<T, E> HeloResult<T, E> { pub fn into_result(self) -> Result<T, E> { if self.is_ok { Ok(self.ok) } else { Err(self.err) } } }\n");
    }
}

fn emit_rust_ffi(pkg_name: &str, ast: &Ast, interner: &Interner, fns: &[usize], m: &NeededMarshals, abi_hash: &str) -> String {
    let macro_pkg = pkg_name.to_ascii_uppercase().replace('-', "_");
    let mut s = format!("// Rust FFI bindings for {pkg_name}\npub const {macro_pkg}_SDK_ABI_HASH: &str = \"{abi_hash}\";\n");
    for p in &ast.ports {
        let pname = interner.resolve(p.name).to_ascii_uppercase();
        let _ = writeln!(s, "pub const PORT_{pname}_ABI_HASH: &str = \"{}\";", hex_encode(&compute_port_abi_hash(p, ast, interner)));
    }
    emit_rust_marshals(m, &mut s);
    for st in ast.structs.iter().filter(|st| st.repr_c || st.repr_packed) {
        let repr = if st.repr_packed { "#[repr(C, packed)]" } else { "#[repr(C)]" };
        let _ = writeln!(s, "\n{repr}\n#[derive(Copy, Clone, Debug)]\npub struct {} {{", interner.resolve(st.name));
        for f in &st.fields {
            let _ = writeln!(s, "    pub {}: {},", interner.resolve(f.name), ffi_to_rust(&classify_type(Some(f.ty), ast, interner)));
        }
        s.push_str("}\n");
    }
    let _ = writeln!(s, "\nextern \"C\" {{");
    for &idx in fns {
        let f = &ast.funcs[idx];
        let ret = ffi_to_rust(&classify_type(f.ret_ty, ast, interner));
        let ps: Vec<String> = f.params.iter().map(|p| format!("{}: {}", interner.resolve(p.name), ffi_to_rust(&classify_type(Some(p.ty), ast, interner)))).collect();
        let _ = writeln!(s, "    pub fn {}({}) -> {ret};", interner.resolve(f.name), ps.join(", "));
    }
    s.push_str("}\n");
    s
}

fn emit_ts_dts(pkg_name: &str, ast: &Ast, interner: &Interner, fns: &[usize], m: &NeededMarshals, abi_hash: &str) -> String {
    let macro_pkg = pkg_name.to_ascii_uppercase().replace('-', "_");
    let mut s = format!("// TypeScript declarations for {pkg_name}\n\nexport const {macro_pkg}_SDK_ABI_HASH = \"{abi_hash}\";\n");
    for p in &ast.ports {
        let pname = interner.resolve(p.name).to_ascii_uppercase();
        let _ = writeln!(s, "export const PORT_{pname}_ABI_HASH = \"{}\";", hex_encode(&compute_port_abi_hash(p, ast, interner)));
    }
    if m.result { s.push_str("export type HeloResult<T, E> = { ok: true; value: T } | { ok: false; error: E };\n"); }
    for st in ast.structs.iter().filter(|st| st.repr_c || st.repr_packed) {
        let _ = writeln!(s, "export interface {} {{", interner.resolve(st.name));
        for f in &st.fields {
            let _ = writeln!(s, "    {}: {};", interner.resolve(f.name), ffi_to_ts(&classify_type(Some(f.ty), ast, interner)));
        }
        s.push_str("}\n");
    }
    for &idx in fns {
        let f = &ast.funcs[idx];
        let ret = ffi_to_ts(&classify_type(f.ret_ty, ast, interner));
        let ps: Vec<String> = f.params.iter().map(|p| format!("{}: {}", interner.resolve(p.name), ffi_to_ts(&classify_type(Some(p.ty), ast, interner)))).collect();
        let _ = writeln!(s, "export function {}({}): {ret};", interner.resolve(f.name), ps.join(", "));
    }
    s
}

pub fn emit_sdk_bindings(pkg_name: &str, ast: &Ast, interner: &Interner, exported_fns: &[usize]) -> (String, String, String) {
    let fns = get_export_indices(ast, exported_fns);
    let m = collect_marshals(ast, interner, &fns);
    let abi_hash = compute_sdk_abi_hash(pkg_name, ast, interner, &fns);
    (
        emit_c_header(pkg_name, ast, interner, &fns, &m, &abi_hash),
        emit_rust_ffi(pkg_name, ast, interner, &fns, &m, &abi_hash),
        emit_ts_dts(pkg_name, ast, interner, &fns, &m, &abi_hash),
    )
}
