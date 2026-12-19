// SPDX-License-Identifier: Apache-2.0

use std::collections::HashSet;

use crate::ast::Expr;
use crate::coc::{
    CAP_AI, CAP_DB, CAP_FFI, CAP_FS, CAP_GPU, CAP_NET, CAP_RNG, CAP_STDIO, CAP_SYS, CAP_TIME,
    CAP_UI,
};
use crate::loader::LoadedProject;
use crate::rt::json::escape_json_string;
use crate::span::{DiagSeverity, Diagnostic, SourceMap, Span};

const CAP_TABLE: &[(u32, &str)] = &[
    (CAP_FS, "fs"),
    (CAP_NET, "net"),
    (CAP_DB, "db"),
    (CAP_FFI, "ffi"),
    (CAP_AI, "ai"),
    (CAP_UI, "ui"),
    (CAP_GPU, "gpu"),
    (CAP_SYS, "sys"),
    (CAP_TIME, "time"),
    (CAP_RNG, "rng"),
    (CAP_STDIO, "stdio"),
];

pub fn cap_names_json(mask: u32) -> String {
    let items: Vec<String> = CAP_TABLE
        .iter()
        .filter(|(bit, _)| mask & bit != 0)
        .map(|(_, name)| format!("\"{}\"", name))
        .collect();
    format!("[{}]", items.join(","))
}

pub fn module_capabilities_json(sm: &SourceMap) -> String {
    let items: Vec<String> = sm
        .files
        .iter()
        .map(|f| {
            format!(
                "{{\"mod_id\":{},\"file\":\"{}\",\"caps\":{}}}",
                f.mod_id,
                escape_json_string(&f.sf.name),
                cap_names_json(f.cap_mask)
            )
        })
        .collect();
    format!("[{}]", items.join(","))
}

fn slice_type_span(proj: &LoadedProject, sp: Span) -> String {
    if sp.end <= sp.start {
        return "_".to_string();
    }
    let Some(mf) = proj.source_map.file_for_pos(sp.start) else {
        return "_".to_string();
    };
    if sp.end > mf.end_offset {
        return "_".to_string();
    }
    let (s, e) = ((sp.start - mf.base_offset) as usize, (sp.end - mf.base_offset) as usize);
    mf.sf.src.get(s..e).map_or_else(|| "_".to_string(), |raw| raw.trim().to_string())
}

pub fn structs_json(proj: &LoadedProject) -> String {
    let items: Vec<String> = proj
        .ast
        .structs
        .iter()
        .filter(|s| !s.is_service)
        .map(|s| {
            let fields: Vec<String> = s
                .fields
                .iter()
                .map(|f| {
                    let ty = slice_type_span(proj, proj.ast.ty_span(f.ty));
                    format!(
                        "{{\"name\":\"{}\",\"type\":\"{}\",\"public\":{}}}",
                        escape_json_string(proj.interner.resolve(f.name)),
                        escape_json_string(&ty),
                        f.is_pub
                    )
                })
                .collect();
            format!(
                "{{\"name\":\"{}\",\"mod_id\":{},\"public\":{},\"fields\":[{}]}}",
                escape_json_string(proj.interner.resolve(s.name)),
                s.mod_id.0,
                s.is_pub,
                fields.join(",")
            )
        })
        .collect();
    format!("[{}]", items.join(","))
}

pub fn enums_json(proj: &LoadedProject) -> String {
    let items: Vec<String> = proj
        .ast
        .enums
        .iter()
        .map(|e| {
            let vars: Vec<String> = e
                .variants
                .iter()
                .map(|v| format!("\"{}\"", escape_json_string(proj.interner.resolve(v.name))))
                .collect();
            format!(
                "{{\"name\":\"{}\",\"mod_id\":{},\"public\":{},\"variants\":[{}]}}",
                escape_json_string(proj.interner.resolve(e.name)),
                e.mod_id.0,
                e.is_pub,
                vars.join(",")
            )
        })
        .collect();
    format!("[{}]", items.join(","))
}

pub fn calls_json(proj: &LoadedProject) -> String {
    let mut edges: Vec<String> = Vec::new();
    let mut seen: HashSet<(u32, String, String)> = HashSet::new();
    for f in &proj.ast.funcs {
        let from = proj.interner.resolve(f.name).to_string();
        let (start, end) = (f.expr_range.0 as usize, (f.expr_range.1 as usize).min(proj.ast.exprs.len()));
        if start >= end {
            continue;
        }
        for expr in &proj.ast.exprs[start..end] {
            let callee = match expr {
                Expr::Call { callee, .. } => Some(proj.interner.resolve(*callee).to_string()),
                Expr::PathCall { ns, member, has_parens: true, .. } => {
                    Some(format!("{}::{}", proj.interner.resolve(*ns), proj.interner.resolve(*member)))
                }
                _ => None,
            };
            if let Some(to) = callee {
                if seen.insert((f.mod_id.0, from.clone(), to.clone())) {
                    edges.push(format!(
                        "{{\"from\":\"{}\",\"to\":\"{}\",\"mod_id\":{}}}",
                        escape_json_string(&from),
                        escape_json_string(&to),
                        f.mod_id.0
                    ));
                }
            }
        }
    }
    format!("[{}]", edges.join(","))
}

pub fn diagnostics_json(sm: &SourceMap, diags: &[Diagnostic]) -> String {
    let items: Vec<String> = diags
        .iter()
        .map(|d| {
            let (mod_id, line) = d
                .labels
                .first()
                .and_then(|l| {
                    sm.file_for_pos(l.span.start).map(|mf| {
                        let (ln, _, _) = mf.sf.line_col(l.span.start.saturating_sub(mf.base_offset));
                        (mf.mod_id, ln)
                    })
                })
                .unwrap_or((0, 0));
            let sev = match d.severity {
                DiagSeverity::Error => "error",
                DiagSeverity::Warning => "warning",
                DiagSeverity::Oracle => "oracle",
            };
            format!(
                "{{\"mod_id\":{},\"line\":{},\"code\":\"{}\",\"severity\":\"{}\",\"message\":\"{}\"}}",
                mod_id,
                line,
                escape_json_string(d.code),
                sev,
                escape_json_string(&d.message)
            )
        })
        .collect();
    format!("[{}]", items.join(","))
}
