// SPDX-License-Identifier: Apache-2.0

use std::fs;
use std::path::Path;

use crate::loader::LoadedProject;
use crate::span::{Diagnostic, FileRole, Span};

#[derive(Clone, Debug, Default)]
struct CustomRule {
    id: String,
    kind: String,
    pattern: String,
    scope: String,
    message: String,
}

fn is_forbidden_override_id(id: &str) -> bool {
    id.starts_with("O101")
        || id.starts_with("O20")
        || id.starts_with("O403")
        || id.starts_with("O50")
}

fn parse_kv_line(line: &str) -> Option<(&str, &str)> {
    let trimmed = line.split('#').next().unwrap_or("").trim();
    if trimmed.is_empty() || trimmed.starts_with('[') {
        return None;
    }
    let (k, v) = trimmed.split_once('=')?;
    Some((k.trim(), v.trim().trim_matches('"')))
}

fn assign_rule_field(rule: &mut CustomRule, key: &str, val: &str) {
    match key {
        "id" => rule.id = val.to_string(),
        "kind" => rule.kind = val.to_string(),
        "pattern" => rule.pattern = val.to_string(),
        "scope" => rule.scope = val.to_string(),
        "message" => rule.message = val.to_string(),
        _ => {}
    }
}

fn parse_custom_rules(toml_path: &Path) -> Vec<CustomRule> {
    let Ok(raw) = fs::read_to_string(toml_path) else {
        return Vec::new();
    };
    let mut rules: Vec<CustomRule> = Vec::new();
    let mut cur: Option<CustomRule> = None;
    let mut in_custom = false;
    for line in raw.lines() {
        let t = line.trim();
        if t == "[[rules.custom]]" {
            if let Some(r) = cur.take() {
                rules.push(r);
            }
            cur = Some(CustomRule { scope: "all".to_string(), ..CustomRule::default() });
            in_custom = true;
            continue;
        }
        if t.starts_with('[') {
            if let Some(r) = cur.take() {
                rules.push(r);
            }
            in_custom = false;
            continue;
        }
        if in_custom {
            if let (Some(r), Some((k, v))) = (cur.as_mut(), parse_kv_line(line)) {
                assign_rule_field(r, k, v);
            }
        }
    }
    if let Some(r) = cur {
        rules.push(r);
    }
    rules
}

fn scope_matches(scope: &str, role: FileRole) -> bool {
    match scope {
        "domain" => role == FileRole::Domain,
        "adapter" => role == FileRole::Adapter,
        "main" => role == FileRole::Main,
        "ui" => role.is_ui(),
        _ => true,
    }
}

fn diag_custom(rule: &CustomRule, span: Span, detail: String) -> Diagnostic {
    let msg = if rule.message.is_empty() {
        format!("[{}] custom rule `{}` violated: {}", rule.id, rule.kind, detail)
    } else {
        format!("[{}] {} ({})", rule.id, rule.message, detail)
    };
    Diagnostic::error("C001", span, msg)
}

fn check_source_pattern_rule(project: &LoadedProject, rule: &CustomRule, diags: &mut Vec<Diagnostic>) {
    let needle = match rule.kind.as_str() {
        "forbid_call" => format!("{}(", rule.pattern),
        "forbid_attr" => format!("#[{}", rule.pattern),
        "forbid_literal" => rule.pattern.clone(),
        _ => return,
    };
    if needle.is_empty() {
        return;
    }
    for mf in &project.source_map.files {
        if mf.role == FileRole::Synthetic || mf.role == FileRole::ExternalPkg {
            continue;
        }
        if !scope_matches(&rule.scope, mf.role) {
            continue;
        }
        for (idx, line) in mf.sf.src.lines().enumerate() {
            let code_part = line.split("//").next().unwrap_or("");
            if code_part.contains(&needle) {
                let sp = Span::new(mf.base_offset, mf.base_offset + 1);
                diags.push(diag_custom(rule, sp, format!("{}:{}", mf.sf.name, idx + 1)));
                break;
            }
        }
    }
}

fn check_forbid_import_rule(project: &LoadedProject, rule: &CustomRule, diags: &mut Vec<Diagnostic>) {
    if rule.pattern.is_empty() {
        return;
    }
    for u in &project.ast.uses {
        let joined = u.path.iter().map(|s| project.interner.resolve(*s)).collect::<Vec<_>>().join("::");
        let role = project.source_map.files.get(u.mod_id.0 as usize).map_or(FileRole::Prod, |f| f.role);
        if scope_matches(&rule.scope, role) && joined.contains(&rule.pattern) {
            diags.push(diag_custom(rule, u.span, format!("use {}", joined)));
        }
    }
}

fn check_require_contract_rule(project: &LoadedProject, rule: &CustomRule, diags: &mut Vec<Diagnostic>) {
    for f in &project.ast.funcs {
        if f.is_test || (rule.scope == "pub_fn" && !f.is_pub) {
            continue;
        }
        let role = project.source_map.files.get(f.mod_id.0 as usize).map_or(FileRole::Prod, |m| m.role);
        if role == FileRole::Synthetic || role == FileRole::ExternalPkg {
            continue;
        }
        if rule.scope != "pub_fn" && !scope_matches(&rule.scope, role) {
            continue;
        }
        if f.requires.is_none() {
            let fname = project.interner.resolve(f.name);
            diags.push(diag_custom(rule, f.name_span, format!("fn {} missing `requires`", fname)));
        }
    }
}

fn validate_rule(rule: &CustomRule, diags: &mut Vec<Diagnostic>) -> bool {
    if rule.id.is_empty() || rule.kind.is_empty() {
        return false;
    }
    if is_forbidden_override_id(&rule.id) {
        diags.push(Diagnostic::error(
            "O000",
            Span::new(0, 0),
            format!("custom rule `{}` cannot override non-negotiable security oracle", rule.id),
        ));
        return false;
    }
    true
}

pub fn check_custom_rules(project: &LoadedProject, diags: &mut Vec<Diagnostic>) {
    let rules = parse_custom_rules(&project.root_dir.join("helo.toml"));
    for rule in &rules {
        if !validate_rule(rule, diags) {
            continue;
        }
        match rule.kind.as_str() {
            "forbid_call" | "forbid_attr" | "forbid_literal" => check_source_pattern_rule(project, rule, diags),
            "forbid_import" => check_forbid_import_rule(project, rule, diags),
            "require_contract" => check_require_contract_rule(project, rule, diags),
            other => diags.push(Diagnostic::error(
                "O000",
                Span::new(0, 0),
                format!("unknown custom rule kind `{}` for rule `{}` in helo.toml", other, rule.id),
            )),
        }
    }
}
