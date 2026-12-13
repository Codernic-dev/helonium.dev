// SPDX-License-Identifier: Apache-2.0

use std::fmt::Write;
use super::{
    UiComponentIr, UiEffectPortIr, UiExternIr, UiFieldIr, UiModuleIr, UiNodeIr, UiRegistrySnapshot,
    UiStateMachineIr,
};

pub fn esc_json(s: &str) -> String {
    let mut out = String::with_capacity(s.len() + 2);
    for c in s.chars() {
        match c {
            '"' => out.push_str("\\\""),
            '\\' => out.push_str("\\\\"),
            '\n' => out.push_str("\\n"),
            '\r' => out.push_str("\\r"),
            '\t' => out.push_str("\\t"),
            c if (c as u32) < 0x20 => { let _ = write!(out, "\\u{:04x}", c as u32); }
            _ => out.push(c),
        }
    }
    out
}

fn opt_str_json(opt: Option<&str>) -> String {
    match opt {
        Some(s) => format!("\"{}\"", esc_json(s)),
        None => "null".to_string(),
    }
}

pub fn render_ui_ir_json(ir: &UiModuleIr) -> String {
    let mut s = String::from("{");
    let _ = write!(
        s,
        "\"schema_version\":\"{}\",\"project_name\":\"{}\",\"registry\":{},",
        esc_json(&ir.schema_version),
        esc_json(&ir.project_name),
        render_registry_json(&ir.registry)
    );
    let comps: Vec<String> = ir.components.iter().map(render_component_json).collect();
    let sms: Vec<String> = ir.state_machines.iter().map(render_sm_json).collect();
    let eps: Vec<String> = ir.effect_ports.iter().map(render_ep_json).collect();
    let exts: Vec<String> = ir.externs.iter().map(render_extern_json).collect();
    let _ = write!(
        s,
        "\"components\":[{}],\"state_machines\":[{}],\"effect_ports\":[{}],\"externs\":[{}]}}",
        comps.join(","), sms.join(","), eps.join(","), exts.join(",")
    );
    s
}

pub fn render_emit_request_json(ir: &UiModuleIr) -> String {
    format!(
        "{{\"schema_version\":\"{}\",\"project_name\":\"{}\",\"registry\":{},\"ir\":{}}}",
        esc_json(&ir.schema_version),
        esc_json(&ir.project_name),
        render_registry_json(&ir.registry),
        render_ui_ir_json(ir)
    )
}

fn render_registry_json(r: &UiRegistrySnapshot) -> String {
    let toks: Vec<String> = r.tokens.iter()
        .map(|(k, v)| format!("\"{}\":\"{}\"", esc_json(k), esc_json(v)))
        .collect();
    let comps: Vec<String> = r.components.iter().map(|(k, v)| {
        format!(
            "\"{}\":{{\"package\":\"{}\",\"export\":\"{}\",\"level\":\"{}\"}}",
            esc_json(k), esc_json(&v.package), esc_json(&v.export_name), esc_json(&v.atomic_level)
        )
    }).collect();
    format!(
        "{{\"design_system\":\"{}\",\"component_library\":\"{}\",\"tokens\":{{{}}},\"components\":{{{}}}}}",
        esc_json(&r.design_system), esc_json(&r.component_library), toks.join(","), comps.join(",")
    )
}

fn render_fields_json(fields: &[UiFieldIr]) -> String {
    let items: Vec<String> = fields.iter().map(|f| {
        format!(
            "{{\"name\":\"{}\",\"helo_ty\":\"{}\",\"ts_ty\":\"{}\"}}",
            esc_json(&f.name), esc_json(&f.helo_ty), esc_json(&f.ts_ty)
        )
    }).collect();
    format!("[{}]", items.join(","))
}

fn render_component_json(c: &UiComponentIr) -> String {
    format!(
        "{{\"name\":\"{}\",\"kebab_name\":\"{}\",\"atomic_kind\":\"{}\",\"fsd_layer\":\"{}\",\"fsd_slice\":\"{}\",\"props_name\":{},\"props_fields\":{},\"requires_expr\":{},\"root\":{}}}",
        esc_json(&c.name), esc_json(&c.kebab_name), esc_json(&c.atomic_kind),
        esc_json(&c.location.fsd_layer), esc_json(&c.location.fsd_slice),
        opt_str_json(c.props_name.as_deref()), render_fields_json(&c.props_fields),
        opt_str_json(c.requires_expr.as_deref()), render_node_json(&c.root)
    )
}

fn render_node_json(n: &UiNodeIr) -> String {
    let styles: Vec<String> = n.styles.iter()
        .map(|(k, v)| format!("[\"{}\",\"{}\"]", esc_json(k), esc_json(v)))
        .collect();
    let children: Vec<String> = n.children.iter().map(render_node_json).collect();
    let arms: Vec<String> = n.arms.iter().map(|a| {
        format!(
            "{{\"variant\":\"{}\",\"binding\":{},\"node\":{}}}",
            esc_json(&a.variant), opt_str_json(a.binding.as_deref()), render_node_json(&a.node)
        )
    }).collect();
    format!(
        "{{\"kind\":\"{}\",\"text_expr\":{},\"styles\":[{}],\"a11y_label\":{},\"a11y_role\":{},\"extern_ref\":{},\"children\":[{}],\"arms\":[{}]}}",
        esc_json(&n.kind), opt_str_json(n.text_expr.as_deref()), styles.join(","),
        opt_str_json(n.a11y_label.as_deref()), opt_str_json(n.a11y_role.as_deref()),
        opt_str_json(n.extern_ref.as_deref()), children.join(","), arms.join(",")
    )
}

fn render_sm_json(sm: &UiStateMachineIr) -> String {
    format!(
        "{{\"name\":\"{}\",\"kebab_name\":\"{}\",\"fsd_layer\":\"{}\",\"is_enum\":{},\"items\":{}}}",
        esc_json(&sm.name), esc_json(&sm.kebab_name), esc_json(&sm.fsd_layer), sm.is_enum, render_fields_json(&sm.items)
    )
}

fn render_ep_json(ep: &UiEffectPortIr) -> String {
    let meths: Vec<String> = ep.methods.iter().map(|m| {
        format!("{{\"name\":\"{}\",\"params\":{},\"ret_ts_ty\":\"{}\"}}", esc_json(&m.name), render_fields_json(&m.params), esc_json(&m.ret_ts_ty))
    }).collect();
    format!(
        "{{\"name\":\"{}\",\"kebab_name\":\"{}\",\"fsd_layer\":\"{}\",\"methods\":[{}],\"circuit_breaker\":[{},{},{}]}}",
        esc_json(&ep.name), esc_json(&ep.kebab_name), esc_json(&ep.fsd_layer), meths.join(","),
        ep.circuit_breaker.0, ep.circuit_breaker.1, ep.circuit_breaker.2
    )
}

fn render_extern_json(ex: &UiExternIr) -> String {
    format!(
        "{{\"name\":\"{}\",\"pkg\":\"{}\",\"symbol\":\"{}\",\"props_fields\":{}}}",
        esc_json(&ex.name), esc_json(&ex.pkg), esc_json(&ex.symbol), render_fields_json(&ex.props_fields)
    )
}
