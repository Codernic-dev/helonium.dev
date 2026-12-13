// Copyright (c) Tadeop. All rights reserved.
// Lowering Python AST into Clean-Architecture MigIR for Helonium.

use crate::model::*;
use super::parser::{PyClass, PyFn, PyModule};

pub fn lower_py_modules(modules: &[PyModule], project_name: &str) -> (MigProject, AuditReport) {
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
        for cls in &m.classes { lower_class(cls, &m.stem, &mut proj, &mut report); }
        for f in &m.funcs { lower_free_fn(f, &m.stem, &mut proj, &mut report); }
    }
    report.summary.tier_a_direct = proj.ports.len() + proj.structs.len();
    report.summary.tier_b_auto_rewrite = proj.funcs.len();
    let total_items = (report.summary.tier_a_direct + report.summary.tier_b_auto_rewrite).max(1);
    report.summary.compatibility_pct = (report.summary.tier_a_direct as f64 / total_items as f64) * 100.0;
    (proj, report)
}

fn lower_class(cls: &PyClass, stem: &str, proj: &mut MigProject, rep: &mut AuditReport) {
    if is_port_class(cls) {
        lower_port(cls, stem, proj, rep);
        return;
    }
    let is_svc = cls.name.ends_with("Service") || cls.fields.iter().any(|(_, t)| t.ends_with("Port"));
    let mut mig_fields = Vec::new();
    for (fname, fty) in &cls.fields {
        let is_port_field = fty.ends_with("Port");
        let helo_ty = if is_port_field { format!("&mut {}", translate_type(fty)) } else { translate_type(fty) };
        mig_fields.push(MigField { is_pub: true, is_inject: is_port_field && is_svc, name: fname.clone(), ty: helo_ty });
    }
    proj.structs.push(MigStruct {
        role: MigRole::Domain, module_stem: stem.to_string(), is_pub: true, is_service: is_svc,
        derive_copy: false, derive_json: !is_svc, name: cls.name.clone(), fields: mig_fields, extracted_consts: Vec::new(),
    });
    for m in &cls.methods {
        lower_method(m, &cls.name, stem, is_svc, proj);
    }
}

fn is_port_class(cls: &PyClass) -> bool {
    cls.name.ends_with("Port")
        || cls.base.as_deref().is_some_and(|b| b == "Protocol" || b == "ABC" || b.ends_with("Port"))
}

fn lower_port(cls: &PyClass, stem: &str, proj: &mut MigProject, _rep: &mut AuditReport) {
    let mut methods = Vec::new();
    for m in &cls.methods {
        let params = m.params.iter().map(|p| MigParam {
            name: p.name.clone(), mutable: false, ty: translate_type(&p.ty), unsigned_bound: false,
        }).collect();
        methods.push(MigPortMethod {
            name: m.name.clone(), mut_self: true, params,
            ret_ty: m.ret_ty.as_deref().map(translate_type), requires: None, ensures: None,
        });
    }
    proj.ports.push(MigPort { module_stem: stem.to_string(), name: cls.name.clone(), methods });
}

fn lower_method(m: &PyFn, class_name: &str, stem: &str, _is_svc: bool, proj: &mut MigProject) {
    let params = m.params.iter().map(|p| MigParam {
        name: p.name.clone(), mutable: false, ty: translate_type(&p.ty), unsigned_bound: false,
    }).collect();
    let body_lines = translate_statements(&m.body_lines);
    proj.funcs.push(MigFn {
        role: MigRole::Domain, module_stem: stem.to_string(), is_pub: true, is_pure: false,
        is_test: false, is_export: false, impl_target: Some(class_name.to_string()),
        impl_port: None, self_mode: Some(true), name: m.name.clone(), params,
        ret_ty: m.ret_ty.as_deref().map(translate_type), requires: None, ensures: None,
        body_lines, caps: CapabilityFlags::default(),
    });
}

fn lower_free_fn(f: &PyFn, stem: &str, proj: &mut MigProject, _rep: &mut AuditReport) {
    let role = if f.is_test { MigRole::UnitTest } else { MigRole::Domain };
    let params = f.params.iter().map(|p| MigParam {
        name: p.name.clone(), mutable: false, ty: translate_type(&p.ty), unsigned_bound: false,
    }).collect();
    let body_lines = translate_statements(&f.body_lines);
    proj.funcs.push(MigFn {
        role, module_stem: stem.to_string(), is_pub: !f.is_test, is_pure: !f.is_test,
        is_test: f.is_test, is_export: false, impl_target: None, impl_port: None,
        self_mode: None, name: f.name.clone(), params,
        ret_ty: f.ret_ty.as_deref().map(translate_type), requires: None, ensures: None,
        body_lines, caps: CapabilityFlags::default(),
    });
}

pub fn translate_type(ty: &str) -> String {
    let t = ty.trim();
    if t == "int" { return "i64".into(); }
    if t == "float" { return "f64".into(); }
    if t == "str" { return "str".into(); }
    if t == "bool" { return "bool".into(); }
    if t == "None" { return "()".into(); }
    if let Some(inner) = t.strip_prefix("Optional[").and_then(|s| s.strip_suffix(']')) {
        return format!("Option<{}>", translate_type(inner));
    }
    if let Some(inner) = t.strip_prefix("List[").and_then(|s| s.strip_suffix(']')) {
        return format!("Vec<{}>", translate_type(inner));
    }
    t.to_string()
}

pub fn translate_statements(lines: &[String]) -> Vec<String> {
    let mut out = Vec::new();
    for line in lines {
        let t = line.trim();
        if t.is_empty() || t == "pass" || t == "..." { continue; }
        if let Some(assert_expr) = t.strip_prefix("assert ") {
            if let Some((lhs, rhs)) = assert_expr.split_once("==") {
                out.push(format!("assert_eq({}, {});", lhs.trim(), rhs.trim()));
            } else {
                out.push(format!("assert_eq({}, true);", assert_expr.trim()));
            }
        } else if let Some(ret) = t.strip_prefix("return ") {
            let r = ret.trim().replace("True", "true").replace("False", "false");
            out.push(format!("return {};", r.trim_end_matches(';')));
        } else if let Some(rem) = t.strip_prefix("self.") {
            out.push(format!("self.{};", rem.trim_end_matches(';')));
        } else {
            let clean = t.replace("True", "true").replace("False", "false");
            let stmt = if clean.ends_with(';') || clean.ends_with('{') || clean.ends_with('}') { clean } else { format!("{};", clean) };
            out.push(stmt);
        }
    }
    out
}
