// SPDX-License-Identifier: Apache-2.0

use crate::loader::LoadedProject;
use super::lower_nodes::lower_block_to_ui_node;
use super::lower_types::{
    extract_props, format_simple_expr, map_type_ref, mod_fsd_location, snake_to_pascal,
    struct_fields_ir, to_kebab_case,
};
use super::{
    UiComponentIr, UiEffectPortIr, UiExternIr, UiFieldIr, UiLocationIr, UiModuleIr,
    UiPortMethodIr, UiRegistrySnapshot, UiStateMachineIr, UI_IR_SCHEMA_VERSION,
};

pub fn lower_project_to_ui_ir(project: &LoadedProject) -> UiModuleIr {
    UiModuleIr {
        schema_version: UI_IR_SCHEMA_VERSION.to_string(),
        project_name: project.project_name.clone(),
        registry: snapshot_registry(project),
        components: lower_sorted_components(project),
        state_machines: lower_sorted_state_machines(project),
        effect_ports: lower_sorted_effect_ports(project),
        externs: lower_sorted_externs(project),
    }
}

fn lower_sorted_components(project: &LoadedProject) -> Vec<UiComponentIr> {
    let mut out: Vec<UiComponentIr> = project
        .ui
        .meta
        .components
        .iter()
        .map(|c| lower_component(project, c))
        .collect();
    out.sort_by(|a, b| {
        a.location.fsd_layer.cmp(&b.location.fsd_layer).then_with(|| a.kebab_name.cmp(&b.kebab_name))
    });
    out
}

fn lower_sorted_state_machines(project: &LoadedProject) -> Vec<UiStateMachineIr> {
    let mut out: Vec<UiStateMachineIr> = project
        .ui
        .meta
        .state_machines
        .iter()
        .map(|sm| lower_state_machine(project, sm))
        .collect();
    out.sort_by(|a, b| a.kebab_name.cmp(&b.kebab_name));
    out
}

fn lower_sorted_effect_ports(project: &LoadedProject) -> Vec<UiEffectPortIr> {
    let mut out: Vec<UiEffectPortIr> = project
        .ui
        .meta
        .effect_ports
        .iter()
        .map(|ep| lower_effect_port(project, ep))
        .collect();
    out.sort_by(|a, b| a.kebab_name.cmp(&b.kebab_name));
    out
}

fn lower_sorted_externs(project: &LoadedProject) -> Vec<UiExternIr> {
    let mut out: Vec<UiExternIr> = project
        .ui
        .meta
        .externs
        .iter()
        .map(|ex| lower_extern(project, ex))
        .collect();
    out.sort_by(|a, b| a.name.cmp(&b.name));
    out
}

fn snapshot_registry(project: &LoadedProject) -> UiRegistrySnapshot {
    let fe = project.coc_manifest.as_ref().and_then(|m| m.frontend.as_ref());
    let ds = if !project.ui.registry.design_system.is_empty() {
        project.ui.registry.design_system.clone()
    } else {
        fe.map(|f| f.design_system.clone())
            .unwrap_or_else(|| "@codernic/design-system".to_string())
    };
    let lib = if !project.ui.registry.component_library.is_empty() {
        project.ui.registry.component_library.clone()
    } else {
        fe.map(|f| f.component_library.clone())
            .unwrap_or_else(|| "@codernic/ui-components".to_string())
    };
    UiRegistrySnapshot {
        design_system: ds,
        component_library: lib,
        tokens: project.ui.registry.tokens.clone(),
        components: project.ui.registry.components.clone(),
    }
}

fn lower_component(project: &LoadedProject, c: &crate::ast::UiComponentDecl) -> UiComponentIr {
    let fdecl = &project.ast.funcs[c.fn_idx];
    let name = project.interner.resolve(c.name).to_string();
    let (fsd_layer, fsd_slice) = mod_fsd_location(project, c.mod_id);
    let (props_name, props_fields) = extract_props(project, fdecl);
    let requires_expr = fdecl.requires.map(|r| format_simple_expr(project, r));
    let root = lower_block_to_ui_node(project, &fdecl.body);
    UiComponentIr {
        name: snake_to_pascal(&name),
        kebab_name: to_kebab_case(&name),
        atomic_kind: c.atomic_kind.as_str().to_string(),
        location: UiLocationIr { fsd_layer, fsd_slice },
        props_name,
        props_fields,
        requires_expr,
        root,
    }
}

fn lower_state_machine(project: &LoadedProject, sm: &crate::ast::UiStateMachineDecl) -> UiStateMachineIr {
    let name = project.interner.resolve(sm.name).to_string();
    let (fsd_layer, _) = mod_fsd_location(project, sm.mod_id);
    let items = if sm.is_enum {
        project.ast.enums.iter().find(|e| e.mod_id == sm.mod_id && e.name == sm.name).map(|e| {
            e.variants.iter().map(|v| {
                let (ht, tt) = v.payload.map(|p| map_type_ref(project, p)).unwrap_or(("()".into(), "undefined".into()));
                UiFieldIr { name: project.interner.resolve(v.name).to_string(), helo_ty: ht, ts_ty: tt }
            }).collect()
        }).unwrap_or_default()
    } else {
        project.ast.structs.iter().find(|s| s.mod_id == sm.mod_id && s.name == sm.name)
            .map(|s| struct_fields_ir(project, s)).unwrap_or_default()
    };
    UiStateMachineIr { name: name.clone(), kebab_name: to_kebab_case(&name), fsd_layer, is_enum: sm.is_enum, items }
}

fn lower_effect_port(project: &LoadedProject, ep: &crate::ast::UiEffectPortDecl) -> UiEffectPortIr {
    let pdecl = &project.ast.ports[ep.port_idx];
    let name = project.interner.resolve(ep.name).to_string();
    let (fsd_layer, _) = mod_fsd_location(project, ep.mod_id);
    let methods = pdecl.methods.iter().map(|m| {
        let params = m.params.iter().map(|p| {
            let (ht, tt) = map_type_ref(project, p.ty);
            UiFieldIr { name: project.interner.resolve(p.name).to_string(), helo_ty: ht, ts_ty: tt }
        }).collect();
        let ret_ts_ty = m.ret_ty.map(|r| map_type_ref(project, r).1).unwrap_or_else(|| "void".to_string());
        UiPortMethodIr { name: project.interner.resolve(m.name).to_string(), params, ret_ts_ty }
    }).collect();
    UiEffectPortIr { name: name.clone(), kebab_name: to_kebab_case(&name), fsd_layer, methods, circuit_breaker: ep.circuit_breaker.unwrap_or((3, 250, 5000)) }
}

fn lower_extern(project: &LoadedProject, ex: &crate::ast::UiExternDecl) -> UiExternIr {
    let name = project.interner.resolve(ex.name).to_string();
    let props_fields = project.ast.structs.iter().find(|s| s.mod_id == ex.mod_id && s.name == ex.name)
        .map(|s| struct_fields_ir(project, s)).unwrap_or_default();
    UiExternIr {
        name,
        pkg: project.interner.resolve(ex.pkg).to_string(),
        symbol: project.interner.resolve(ex.symbol).to_string(),
        props_fields,
    }
}
