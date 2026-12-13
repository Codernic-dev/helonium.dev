// SPDX-License-Identifier: Apache-2.0

use std::fmt::Write;
use crate::ast::{Ast, TypeRef, TypeRefId};
use crate::intern::Interner;
use crate::sdk::{compute_port_abi_hash, hex_encode};

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum FfiType {
    Void, I8, U8, I32, U32, I64, U64, F32, F64, Bool, Str, Bytes, Json,
    Named(String),
    Option(Box<FfiType>),
    Result(Box<FfiType>, Box<FfiType>),
    Vec(Box<FfiType>),
    Ptr,
}

pub fn classify_type(id: Option<TypeRefId>, ast: &Ast, interner: &Interner) -> FfiType {
    let Some(id) = id else { return FfiType::Void; };
    let Some(tr) = ast.type_refs.get(id.0 as usize) else { return FfiType::Ptr; };
    match tr {
        TypeRef::Unit => FfiType::Void,
        TypeRef::Named(s) => classify_named(interner.resolve(*s), ast, interner),
        TypeRef::Generic { base, arg } => match interner.resolve(*base) {
            "Option" => FfiType::Option(Box::new(classify_type(Some(*arg), ast, interner))),
            "Vec" => FfiType::Vec(Box::new(classify_type(Some(*arg), ast, interner))),
            _ => FfiType::Ptr,
        },
        TypeRef::Generic2 { base, arg1, arg2 } if interner.resolve(*base) == "Result" => {
            FfiType::Result(
                Box::new(classify_type(Some(*arg1), ast, interner)),
                Box::new(classify_type(Some(*arg2), ast, interner)),
            )
        }
        TypeRef::Ref { inner, .. } => classify_type(Some(*inner), ast, interner),
        _ => FfiType::Ptr,
    }
}

fn classify_named(name: &str, ast: &Ast, interner: &Interner) -> FfiType {
    match name {
        "i8" => FfiType::I8, "u8" => FfiType::U8, "i32" => FfiType::I32, "u32" => FfiType::U32,
        "i64" => FfiType::I64, "u64" => FfiType::U64, "f32" => FfiType::F32, "f64" => FfiType::F64,
        "bool" => FfiType::Bool, "str" => FfiType::Str, "Bytes" => FfiType::Bytes, "Json" => FfiType::Json,
        other => {
            if ast.structs.iter().any(|s| (s.repr_c || s.repr_packed) && interner.resolve(s.name) == other) {
                FfiType::Named(other.to_string())
            } else {
                FfiType::Ptr
            }
        }
    }
}

pub fn ffi_to_c(ty: &FfiType) -> String {
    match ty {
        FfiType::Void => "void".into(), FfiType::I8 => "int8_t".into(), FfiType::U8 => "uint8_t".into(),
        FfiType::I32 => "int32_t".into(), FfiType::U32 => "uint32_t".into(),
        FfiType::I64 => "int64_t".into(), FfiType::U64 => "uint64_t".into(),
        FfiType::F32 => "float".into(), FfiType::F64 => "double".into(),
        FfiType::Bool => "bool".into(), FfiType::Str => "const char*".into(),
        FfiType::Bytes => "HeloBytes".into(), FfiType::Json => "HeloJson".into(),
        FfiType::Named(n) => n.clone(),
        FfiType::Option(inner) => format!("HeloOption_{}", mangle_c_ident(inner)),
        FfiType::Result(ok, err) => format!("HeloResult_{}_{}", mangle_c_ident(ok), mangle_c_ident(err)),
        FfiType::Vec(_) | FfiType::Ptr => "void*".into(),
    }
}

pub fn mangle_c_ident(ty: &FfiType) -> String {
    match ty {
        FfiType::Void => "void".into(), FfiType::I8 => "i8".into(), FfiType::U8 => "u8".into(),
        FfiType::I32 => "i32".into(), FfiType::U32 => "u32".into(), FfiType::I64 => "i64".into(),
        FfiType::U64 => "u64".into(), FfiType::F32 => "f32".into(), FfiType::F64 => "f64".into(),
        FfiType::Bool => "bool".into(), FfiType::Str => "str".into(), FfiType::Bytes => "bytes".into(),
        FfiType::Json => "json".into(), FfiType::Named(n) => n.clone(),
        _ => "ptr".into(),
    }
}

pub fn ffi_to_rust(ty: &FfiType) -> String {
    match ty {
        FfiType::Void => "()".into(), FfiType::I8 => "i8".into(), FfiType::U8 => "u8".into(),
        FfiType::I32 => "i32".into(), FfiType::U32 => "u32".into(), FfiType::I64 => "i64".into(),
        FfiType::U64 => "u64".into(), FfiType::F32 => "f32".into(), FfiType::F64 => "f64".into(),
        FfiType::Bool => "bool".into(), FfiType::Str => "*const u8".into(),
        FfiType::Bytes => "HeloBytes".into(), FfiType::Json => "HeloJson".into(),
        FfiType::Named(n) => n.clone(),
        FfiType::Option(inner) => format!("HeloOption<{}>", ffi_to_rust(inner)),
        FfiType::Result(ok, err) => format!("HeloResult<{}, {}>", ffi_to_rust(ok), ffi_to_rust(err)),
        FfiType::Vec(_) | FfiType::Ptr => "*mut ()".into(),
    }
}

pub fn ffi_to_ts(ty: &FfiType) -> String {
    match ty {
        FfiType::Void => "void".into(),
        FfiType::I8 | FfiType::U8 | FfiType::I32 | FfiType::U32 | FfiType::F32 | FfiType::F64 => "number".into(),
        FfiType::I64 | FfiType::U64 => "bigint".into(),
        FfiType::Bool => "boolean".into(), FfiType::Str => "string".into(),
        FfiType::Bytes => "Uint8Array".into(), FfiType::Json => "unknown".into(),
        FfiType::Named(n) => n.clone(),
        FfiType::Option(inner) => format!("{} | null", ffi_to_ts(inner)),
        FfiType::Result(ok, err) => format!("HeloResult<{}, {}>", ffi_to_ts(ok), ffi_to_ts(err)),
        FfiType::Vec(inner) => format!("Array<{}>", ffi_to_ts(inner)),
        FfiType::Ptr => "unknown".into(),
    }
}

pub fn compute_sdk_abi_hash(pkg_name: &str, ast: &Ast, interner: &Interner, fns: &[usize]) -> String {
    let mut buf = format!("sdk:{pkg_name}:");
    for p in &ast.ports {
        let _ = write!(buf, "P:{}={};", interner.resolve(p.name), hex_encode(&compute_port_abi_hash(p, ast, interner)));
    }
    for st in &ast.structs {
        if st.repr_c || st.repr_packed {
            let _ = write!(buf, "S:{}:p={}:", interner.resolve(st.name), st.repr_packed);
            for f in &st.fields {
                let _ = write!(buf, "{}:{:?},", interner.resolve(f.name), classify_type(Some(f.ty), ast, interner));
            }
        }
    }
    for &idx in fns {
        let f = &ast.funcs[idx];
        let _ = write!(buf, "F:{}(", interner.resolve(f.name));
        for p in &f.params {
            let _ = write!(buf, "{}:{:?},", interner.resolve(p.name), classify_type(Some(p.ty), ast, interner));
        }
        let _ = write!(buf, ")->{:?};", classify_type(f.ret_ty, ast, interner));
    }
    hex_encode(&crate::blake3::hash_bytes(buf.as_bytes()))
}
