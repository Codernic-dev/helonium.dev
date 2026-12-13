// Copyright (c) Tadeop. All rights reserved.
// Intermediate Migration Representation (MigIR) between `syn` AST and Helonium `.hl`.

use std::collections::BTreeMap;
use super::report::CapabilityFlags;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Default)]
pub enum SourceLang {
    #[default]
    Auto,
    Rust,
    Python,
    TypeScript,
    Go,
}

impl SourceLang {
    pub fn parse(s: &str) -> Option<Self> {
        match s.trim().to_ascii_lowercase().as_str() {
            "auto" => Some(Self::Auto),
            "rust" | "rs" => Some(Self::Rust),
            "python" | "py" => Some(Self::Python),
            "typescript" | "ts" => Some(Self::TypeScript),
            "go" | "golang" => Some(Self::Go),
            _ => None,
        }
    }

    pub fn name(self) -> &'static str {
        match self {
            Self::Auto => "auto",
            Self::Rust => "rust",
            Self::Python => "python",
            Self::TypeScript => "typescript",
            Self::Go => "go",
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub enum MigRole {
    Port,
    Domain,
    Adapter,
    Main,
    Mock,
    UnitTest,
    IntegTest,
}

#[derive(Clone, Debug)]
pub struct MigParam {
    pub name: String,
    pub mutable: bool,
    pub ty: String,
    pub unsigned_bound: bool,
}

#[derive(Clone, Debug)]
pub struct MigPortMethod {
    pub name: String,
    pub mut_self: bool,
    pub params: Vec<MigParam>,
    pub ret_ty: Option<String>,
    pub requires: Option<String>,
    pub ensures: Option<String>,
}

#[derive(Clone, Debug)]
pub struct MigPort {
    pub module_stem: String,
    pub name: String,
    pub methods: Vec<MigPortMethod>,
}

#[derive(Clone, Debug)]
pub struct MigField {
    pub is_pub: bool,
    pub is_inject: bool,
    pub name: String,
    pub ty: String,
}

#[derive(Clone, Debug)]
pub struct MigStruct {
    pub role: MigRole,
    pub module_stem: String,
    pub is_pub: bool,
    pub is_service: bool,
    pub derive_copy: bool,
    pub derive_json: bool,
    pub name: String,
    pub fields: Vec<MigField>,
    pub extracted_consts: Vec<(String, String, String)>,
}

#[derive(Clone, Debug)]
pub struct MigVariant {
    pub name: String,
    pub payload_ty: Option<String>,
}

#[derive(Clone, Debug)]
pub struct MigEnum {
    pub module_stem: String,
    pub is_pub: bool,
    pub derive_copy: bool,
    pub name: String,
    pub variants: Vec<MigVariant>,
}

#[derive(Clone, Debug)]
pub struct MigFn {
    pub role: MigRole,
    pub module_stem: String,
    pub is_pub: bool,
    pub is_pure: bool,
    pub is_test: bool,
    pub is_export: bool,
    pub impl_target: Option<String>,
    pub impl_port: Option<String>,
    pub self_mode: Option<bool>,
    pub name: String,
    pub params: Vec<MigParam>,
    pub ret_ty: Option<String>,
    pub requires: Option<String>,
    pub ensures: Option<String>,
    pub body_lines: Vec<String>,
    pub caps: CapabilityFlags,
}

#[derive(Clone, Debug)]
pub struct MigMock {
    pub module_stem: String,
    pub name: String,
    pub port_name: String,
    pub fields: Vec<MigField>,
    pub methods: Vec<MigFn>,
}

#[derive(Clone, Debug)]
pub struct FfiBridgeFn {
    pub name: String,
    pub params: Vec<(String, String, String)>,
    pub ret_rust_ty: Option<String>,
    pub ret_helo_ty: Option<String>,
    pub original_rust_src: String,
}

#[derive(Clone, Debug, Default)]
pub struct MigProject {
    pub name: String,
    pub version: String,
    pub is_app: bool,
    pub features: Vec<String>,
    pub root_caps: CapabilityFlags,
    pub ports: Vec<MigPort>,
    pub structs: Vec<MigStruct>,
    pub enums: Vec<MigEnum>,
    pub funcs: Vec<MigFn>,
    pub mocks: Vec<MigMock>,
    pub ffi_fns: Vec<FfiBridgeFn>,
    pub service_constructors: BTreeMap<String, String>,
    pub sliced_fns: usize,
    pub sliced_files: usize,
}
