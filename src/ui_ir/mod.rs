// SPDX-License-Identifier: Apache-2.0

pub mod blueprint;
pub mod blueprint_xml;
pub mod json;
pub mod lower;
pub mod lower_nodes;
pub mod lower_types;

use std::collections::BTreeMap;
use crate::loader::ui_roles::UiComponentEntry;

pub const UI_IR_SCHEMA_VERSION: &str = "helo-ui-ir/v1";

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct UiLocationIr {
    pub fsd_layer: String,
    pub fsd_slice: String,
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct UiFieldIr {
    pub name: String,
    pub helo_ty: String,
    pub ts_ty: String,
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct UiMatchArmIr {
    pub variant: String,
    pub binding: Option<String>,
    pub node: UiNodeIr,
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct UiNodeIr {
    pub kind: String,
    pub text_expr: Option<String>,
    pub styles: Vec<(String, String)>,
    pub a11y_label: Option<String>,
    pub a11y_role: Option<String>,
    pub extern_ref: Option<String>,
    pub children: Vec<UiNodeIr>,
    pub arms: Vec<UiMatchArmIr>,
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct UiComponentIr {
    pub name: String,
    pub kebab_name: String,
    pub atomic_kind: String,
    pub location: UiLocationIr,
    pub props_name: Option<String>,
    pub props_fields: Vec<UiFieldIr>,
    pub requires_expr: Option<String>,
    pub root: UiNodeIr,
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct UiStateMachineIr {
    pub name: String,
    pub kebab_name: String,
    pub fsd_layer: String,
    pub is_enum: bool,
    pub items: Vec<UiFieldIr>,
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct UiPortMethodIr {
    pub name: String,
    pub params: Vec<UiFieldIr>,
    pub ret_ts_ty: String,
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct UiEffectPortIr {
    pub name: String,
    pub kebab_name: String,
    pub fsd_layer: String,
    pub methods: Vec<UiPortMethodIr>,
    pub circuit_breaker: (i64, i64, i64),
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct UiExternIr {
    pub name: String,
    pub pkg: String,
    pub symbol: String,
    pub props_fields: Vec<UiFieldIr>,
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct UiRegistrySnapshot {
    pub design_system: String,
    pub component_library: String,
    pub tokens: BTreeMap<String, String>,
    pub components: BTreeMap<String, UiComponentEntry>,
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct UiModuleIr {
    pub schema_version: String,
    pub project_name: String,
    pub registry: UiRegistrySnapshot,
    pub components: Vec<UiComponentIr>,
    pub state_machines: Vec<UiStateMachineIr>,
    pub effect_ports: Vec<UiEffectPortIr>,
    pub externs: Vec<UiExternIr>,
}

pub use json::{render_emit_request_json, render_ui_ir_json};
pub use lower::lower_project_to_ui_ir;
