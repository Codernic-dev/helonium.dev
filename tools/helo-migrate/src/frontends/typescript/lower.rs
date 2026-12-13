// Copyright (c) Tadeop. All rights reserved.
// Lowering TypeScript AST into Clean-Architecture MigIR for Helonium.

use crate::model::*;
use super::parser::{TsClass, TsFn, TsInterface, TsModule};

pub fn lower_ts_modules(modules: &[TsModule], project_name: &str) -> (MigProject, AuditReport) {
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
        for iface in &m.interfaces { lower_interface(iface, &m.stem, &mut proj); }
        for cls in &m.classes { lower_class(cls, &m.stem, &mut proj); }
        for f in &m.funcs { lower_free_fn(f, &m.stem, &mut proj); }
    }
    report.summary.tier_a_direct = proj.ports.len() + proj.structs.len();
    report.summary.tier_b_auto_rewrite = proj.funcs.len();
    let total_items = (report.summary.tier_a_direct + report.summary.tier_b_auto_rewrite).max(1);
    report.summary.compatibility_pct = (report.summary.tier_a_direct as f64 / total_items as f64) * 100.0;
    (proj, report)
}

fn lower_interface(iface: &TsInterface, stem: &str, proj: &mut MigProject) {
    if iface.name.ends_with("Port") || !iface.methods.is_empty() {
        let mut methods = Vec::new();
        for m in &iface.methods {
            let params = m.params.iter().map(|p| MigParam {
                name: p.name.clone(), mutable: false, ty: translate_type(&p.ty), unsigned_bound: false,
            }).collect();
            methods.push(MigPortMethod {
                name: m.name.clone(), mut_self: true, params,
                ret_ty: m.ret_ty.as_deref().map(translate_type), requires: None, ensures: None,
            });
        }
        proj.ports.push(MigPort { module_stem: stem.to_string(), name: iface.name.clone(), methods });
    } else {
        let fields = iface.fields.iter().map(|(n, t)| MigField {
            is_pub: true, is_inject: false, name: n.clone(), ty: translate_type(t),
        }).collect();
        proj.structs.push(MigStruct {
            role: MigRole::Domain, module_stem: stem.to_string(), is_pub: true, is_service: false,
            derive_copy: false, derive_json: true, name: iface.name.clone(), fields, extracted_consts: Vec::new(),
        });
    }
}

fn lower_class(cls: &TsClass, stem: &str, proj: &mut MigProject) {
    let is_svc = cls.name.ends_with("Service") || cls.fields.iter().any(|(_, t)| t.ends_with("Port"));
    let mut fields = Vec::new();
    for (fname, fty) in &cls.fields {
        let is_port_field = fty.ends_with("Port");
        let helo_ty = if is_port_field { format!("&mut {}", translate_type(fty)) } else { translate_type(fty) };
        fields.push(MigField { is_pub: true, is_inject: is_port_field && is_svc, name: fname.clone(), ty: helo_ty });
    }
    proj.structs.push(MigStruct {
        role: MigRole::Domain, module_stem: stem.to_string(), is_pub: true, is_service: is_svc,
        derive_copy: false, derive_json: !is_svc, name: cls.name.clone(), fields, extracted_consts: Vec::new(),
    });
    for m in &cls.methods {
        let params = m.params.iter().map(|p| MigParam {
            name: p.name.clone(), mutable: false, ty: translate_type(&p.ty), unsigned_bound: false,
        }).collect();
        let body_lines = translate_statements(&m.body_lines);
        proj.funcs.push(MigFn {
            role: MigRole::Domain, module_stem: stem.to_string(), is_pub: true, is_pure: false,
            is_test: false, is_export: false, impl_target: Some(cls.name.clone()),
            impl_port: None, self_mode: Some(true), name: m.name.clone(), params,
            ret_ty: m.ret_ty.as_deref().map(translate_type), requires: None, ensures: None,
            body_lines, caps: CapabilityFlags::default(),
        });
    }
}

fn lower_free_fn(f: &TsFn, stem: &str, proj: &mut MigProject) {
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
    let t = ty.trim().trim_end_matches(';');
    if t == "number" { return "i64".into(); }
    if t == "string" { return "str".into(); }
    if t == "boolean" { return "bool".into(); }
    if t == "void" { return "()".into(); }
    t.to_string()
}

pub fn translate_statements(lines: &[String]) -> Vec<String> {
    let mut out = Vec::new();
    for line in lines {
        let t = line.trim();
        if t.is_empty() || t == "{" || t == "}" { continue; }
        if let Some((expect_part, after_to_be)) = t.split_once(".toBe(") {
            let actual = expect_part.trim().strip_prefix("expect(").and_then(|s| s.strip_suffix(')')).unwrap_or(expect_part);
            let expected = after_to_be.trim_end_matches(';').trim_end_matches(')');
            out.push(format!("assert_eq({}, {});", actual.trim(), expected.trim()));
        } else if t.contains("assert.strictEqual(") || t.contains("assert.equal(") {
            let open = t.find('(').unwrap_or(0) + 1;
            let close = t.rfind(')').unwrap_or(t.len());
            let args = &t[open..close];
            if let Some((lhs, rhs)) = args.split_once(',') {
                out.push(format!("assert_eq({}, {});", lhs.trim(), rhs.trim()));
            }
        } else {
            let fixed = t.replace("this.", "self.").replace("const ", "let ").replace("===", "==");
            let stmt = if fixed.ends_with(';') || fixed.ends_with('{') || fixed.ends_with('}') { fixed } else { format!("{};", fixed) };
            out.push(stmt);
        }
    }
    out
}
