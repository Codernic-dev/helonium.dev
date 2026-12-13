// Copyright (c) Tadeop. All rights reserved.
// Lowering Go AST into Clean-Architecture MigIR for Helonium.

use crate::model::*;
use super::parser::{GoFn, GoInterface, GoModule, GoStruct};

pub fn lower_go_modules(modules: &[GoModule], project_name: &str) -> (MigProject, AuditReport) {
    let mut proj = MigProject { name: project_name.to_string(), version: "0.1.0".into(), ..Default::default() };
    let mut report = AuditReport {
        project_name: project_name.to_string(), summary: AuditSummary::default(),
        required_capabilities: Vec::new(), required_features: Vec::new(),
        crate_mappings: Vec::new(), items: Vec::new(),
    };

    for m in modules {
        report.summary.total_files += 1;
        report.summary.total_lines += m.raw_lines;
        if m.raw_lines > 200 { report.summary.oversized_files_gt_200 += 1; }
        for iface in &m.interfaces { lower_go_interface(iface, &m.stem, &mut proj); }
        for st in &m.structs { lower_go_struct(st, &m.stem, &mut proj); }
        for f in &m.funcs { lower_go_fn(f, &m.stem, &mut proj); }
    }
    report.summary.tier_a_direct = proj.ports.len() + proj.structs.len();
    report.summary.tier_b_auto_rewrite = proj.funcs.len();
    let total_items = (report.summary.tier_a_direct + report.summary.tier_b_auto_rewrite).max(1);
    report.summary.compatibility_pct = (report.summary.tier_a_direct as f64 / total_items as f64) * 100.0;
    (proj, report)
}

fn lower_go_interface(iface: &GoInterface, stem: &str, proj: &mut MigProject) {
    let mut methods = Vec::new();
    for m in &iface.methods {
        let params = m.params.iter().map(|p| MigParam {
            name: p.name.to_ascii_lowercase(), mutable: false, ty: translate_type(&p.ty), unsigned_bound: false,
        }).collect();
        methods.push(MigPortMethod {
            name: m.name.to_ascii_lowercase(), mut_self: true, params,
            ret_ty: m.ret_ty.as_deref().map(translate_type), requires: None, ensures: None,
        });
    }
    proj.ports.push(MigPort { module_stem: stem.to_string(), name: iface.name.clone(), methods });
}

fn lower_go_struct(st: &GoStruct, stem: &str, proj: &mut MigProject) {
    let is_svc = st.name.ends_with("Service") || st.fields.iter().any(|(_, t)| t.ends_with("Port"));
    let mut fields = Vec::new();
    for (fname, fty) in &st.fields {
        let is_port_field = fty.ends_with("Port");
        let helo_ty = if is_port_field { format!("&mut {}", translate_type(fty)) } else { translate_type(fty) };
        fields.push(MigField { is_pub: true, is_inject: is_port_field && is_svc, name: fname.to_ascii_lowercase(), ty: helo_ty });
    }
    proj.structs.push(MigStruct {
        role: MigRole::Domain, module_stem: stem.to_string(), is_pub: true, is_service: is_svc,
        derive_copy: false, derive_json: !is_svc, name: st.name.clone(), fields, extracted_consts: Vec::new(),
    });
}

fn lower_go_fn(f: &GoFn, stem: &str, proj: &mut MigProject) {
    let is_method = f.receiver.is_some();
    let role = if f.is_test { MigRole::UnitTest } else { MigRole::Domain };
    let params = f.params.iter().map(|p| MigParam {
        name: p.name.to_ascii_lowercase(), mutable: false, ty: translate_type(&p.ty), unsigned_bound: false,
    }).collect();
    let body_lines = translate_go_statements(&f.body_lines, f.receiver_var.as_deref());
    let fname = f.name.to_ascii_lowercase();
    proj.funcs.push(MigFn {
        role, module_stem: stem.to_string(), is_pub: !f.is_test, is_pure: !f.is_test && !is_method,
        is_test: f.is_test, is_export: false, impl_target: f.receiver.clone(),
        impl_port: None, self_mode: if is_method { Some(true) } else { None },
        name: fname, params, ret_ty: f.ret_ty.as_deref().map(translate_type),
        requires: None, ensures: None, body_lines, caps: CapabilityFlags::default(),
    });
}

pub fn translate_type(ty: &str) -> String {
    let t = ty.trim().trim_start_matches('*');
    if t.contains("(error)") || t.ends_with(", error)") || t == "error" {
        let inner = t.trim_start_matches('(').split(',').next().unwrap_or("i64").trim();
        return format!("Result<{}, str>", translate_type(inner));
    }
    if t == "int" || t == "int64" || t == "int32" || t == "uint64" || t == "uint" { return "i64".into(); }
    if t == "float64" || t == "float32" { return "f64".into(); }
    if t == "string" { return "str".into(); }
    if t == "bool" { return "bool".into(); }
    t.to_string()
}

pub fn translate_go_statements(lines: &[String], receiver_var: Option<&str>) -> Vec<String> {
    let mut out = Vec::new();
    for line in lines {
        let mut t = line.trim().to_string();
        if t.is_empty() || t == "{" || t == "}" || t.contains("t.Errorf(") || t.contains("t.Fatalf(") {
            continue;
        }
        if let Some(rvar) = receiver_var {
            let pfx = format!("{}.", rvar);
            if t.contains(&pfx) {
                t = t.replace(&pfx, "self.");
            }
        }
        if let Some((lhs, rhs)) = t.split_once(":=") {
            out.push(format!("let {} = {};", lhs.trim(), rhs.trim().trim_end_matches(';')));
        } else if let Some((var, val)) = t.split_once(" = ") {
            let lhs = if var.contains('.') { format!("self.{}", var.split('.').next_back().unwrap_or(var).to_ascii_lowercase()) } else { var.to_string() };
            out.push(format!("{} = {};", lhs, val.trim_end_matches(';')));
        } else if let Some(ret) = t.strip_prefix("return ") {
            let r = ret.trim().trim_end_matches(';');
            if r.contains("nil") && r.contains(',') {
                let first = r.split(',').next().unwrap_or("0").trim();
                out.push(format!("return Ok({});", first));
            } else {
                out.push(format!("return {};", r));
            }
        } else {
            let stmt = if t.ends_with(';') || t.ends_with('{') || t.ends_with('}') { t } else { format!("{};", t) };
            out.push(stmt);
        }
    }
    out
}
