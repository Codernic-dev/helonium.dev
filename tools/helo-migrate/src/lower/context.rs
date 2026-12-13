// Copyright (c) Tadeop. All rights reserved.
// Global & function-local symbol tables for Rust -> Helonium AST lowering.

use std::collections::{BTreeMap, BTreeSet};
use crate::model::{CapabilityFlags, MigrationTier, MigEnum, MigProject, MigStruct};

#[derive(Clone, Debug, Default)]
pub struct EnumPayloadInfo {
    pub payload_struct: String,
    pub field_names: Vec<String>,
    pub is_tuple: bool,
}

#[derive(Clone, Debug, Default)]
pub struct ServiceLayout {
    pub port_fields: Vec<(String, String, bool)>,
    pub extracted_consts: Vec<(String, String, String)>,
    pub ctor_param_order: Vec<(usize, bool)>,
}

#[derive(Default)]
pub struct LowerCtx {
    pub type_aliases: BTreeMap<String, syn::Type>,
    pub consts: BTreeMap<String, (String, String)>,
    pub traits_to_ports: BTreeMap<String, String>,
    pub port_needs_mut: BTreeMap<String, bool>,
    pub port_method_mut: BTreeMap<(String, String), bool>,
    pub service_layouts: BTreeMap<String, ServiceLayout>,
    pub enum_variants: BTreeMap<String, BTreeSet<String>>,
    pub variant_owner: BTreeMap<String, String>,
    pub multi_payloads: BTreeMap<(String, String), EnumPayloadInfo>,
    pub copy_types: BTreeSet<String>,
    pub json_structs: BTreeSet<String>,
    pub option_types: BTreeMap<String, String>,
    pub result_types: BTreeMap<String, String>,
    pub fn_ret_types: BTreeMap<String, String>,
    pub fn_taint: BTreeMap<String, CapabilityFlags>,
    pub fn_tier: BTreeMap<String, MigrationTier>,
    pub generic_structs: BTreeSet<String>,
    pub generic_fns: BTreeSet<String>,
    pub struct_fields: BTreeMap<(String, String), String>,
    pub synth_structs: Vec<MigStruct>,
    pub synth_enums: Vec<MigEnum>,
}

impl LowerCtx {
    pub fn is_copy_ty(&self, ty: &str) -> bool {
        let base = ty.trim_start_matches("&mut ").trim_start_matches('&');
        if matches!(base, "i64" | "f64" | "bool" | "str" | "()" | "Secret<str>") {
            return !ty.starts_with("&mut ");
        }
        if ty.starts_with('&') && !ty.starts_with("&mut ") {
            return true;
        }
        self.copy_types.contains(base)
    }

    pub fn register_option(&mut self, inner_helo: &str) -> String {
        let suffix = sanitize_type_ident(inner_helo);
        let enum_name = format!("Option{}", suffix);
        self.option_types
            .entry(enum_name.clone())
            .or_insert_with(|| inner_helo.to_string());
        enum_name
    }

    pub fn register_result(&mut self, ok_helo: &str) -> String {
        let suffix = sanitize_type_ident(ok_helo);
        let enum_name = format!("Result{}", suffix);
        self.result_types
            .entry(enum_name.clone())
            .or_insert_with(|| ok_helo.to_string());
        enum_name
    }

    pub fn flush_synthesized_types(&mut self, proj: &mut MigProject) {
        for (ename, inner) in &self.option_types {
            let is_copy = self.is_copy_ty(inner);
            if is_copy { self.copy_types.insert(ename.clone()); }
            let variants = vec![
                crate::model::MigVariant {
                    name: "Some".into(),
                    payload_ty: if inner == "()" { None } else { Some(inner.clone()) },
                },
                crate::model::MigVariant { name: "None".into(), payload_ty: None },
            ];
            proj.enums.push(MigEnum {
                module_stem: "std_types".into(), is_pub: true,
                derive_copy: is_copy, name: ename.clone(), variants,
            });
        }
        for (ename, ok_ty) in &self.result_types {
            let is_copy = self.is_copy_ty(ok_ty);
            if is_copy { self.copy_types.insert(ename.clone()); }
            let variants = vec![
                crate::model::MigVariant {
                    name: "Ok".into(),
                    payload_ty: if ok_ty == "()" { None } else { Some(ok_ty.clone()) },
                },
                crate::model::MigVariant { name: "Err".into(), payload_ty: Some("str".into()) },
            ];
            proj.enums.push(MigEnum {
                module_stem: "std_types".into(), is_pub: true,
                derive_copy: is_copy, name: ename.clone(), variants,
            });
        }
        proj.structs.append(&mut self.synth_structs);
        proj.enums.append(&mut self.synth_enums);
    }
}

#[derive(Clone, Default)]
pub struct FnScope {
    pub locals: BTreeMap<String, String>,
    pub ret_ty: Option<String>,
    pub self_struct: Option<String>,
    pub temp_counter: usize,
    pub pre_stmts: Vec<String>,
}

impl FnScope {
    pub fn fresh_tmp(&mut self, prefix: &str) -> String {
        let id = self.temp_counter;
        self.temp_counter += 1;
        format!("__{}_{}", prefix, id)
    }

    pub fn lookup_ty(&self, name: &str) -> Option<&str> {
        self.locals.get(name).map(|s| s.as_str())
    }
}

pub fn sanitize_type_ident(helo_ty: &str) -> String {
    if helo_ty == "()" {
        return "Unit".to_string();
    }
    let cleaned = helo_ty
        .replace("&mut ", "MutRef")
        .replace('&', "Ref")
        .replace('<', "_")
        .replace('>', "");
    let mut chars = cleaned.chars();
    match chars.next() {
        Some(c) => c.to_ascii_uppercase().to_string() + chars.as_str(),
        None => "Val".to_string(),
    }
}
