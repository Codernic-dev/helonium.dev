// SPDX-License-Identifier: Apache-2.0

use crate::rt::json::escape_json_string;

use super::diagnostic::{Diagnostic, Label, SuggestedFix};
use super::source_map::SourceMap;
use super::Span;

fn opt_str_json(val: Option<&str>) -> String {
    match val {
        Some(s) => format!("\"{}\"", escape_json_string(s)),
        None => "null".to_string(),
    }
}

pub fn resolve_span_json(sm: Option<&SourceMap>, span: Span) -> String {
    if let Some(map) = sm {
        if let Some(mf) = map.file_for_pos(span.start) {
            let ls = span.start.saturating_sub(mf.base_offset);
            let le = span.end.saturating_sub(mf.base_offset);
            let (line, col, _) = mf.sf.line_col(ls);
            let (end_line, end_col, _) = mf.sf.line_col(le);
            return format!(
                "{{\"file\":\"{}\",\"byte_start\":{},\"byte_end\":{},\"line\":{},\"col\":{},\"end_line\":{},\"end_col\":{}}}",
                escape_json_string(&mf.sf.name),
                ls,
                le,
                line,
                col,
                end_line,
                end_col
            );
        }
    }
    format!(
        "{{\"file\":\"<memory>\",\"byte_start\":{},\"byte_end\":{},\"line\":1,\"col\":1,\"end_line\":1,\"end_col\":1}}",
        span.start, span.end
    )
}

fn label_to_json(sm: Option<&SourceMap>, lbl: &Label) -> String {
    format!(
        "{{\"is_primary\":{},\"message\":\"{}\",\"span\":{}}}",
        lbl.is_primary,
        escape_json_string(&lbl.message),
        resolve_span_json(sm, lbl.span)
    )
}

fn suggested_fix_to_json(sm: Option<&SourceMap>, fix: Option<&SuggestedFix>) -> String {
    match fix {
        Some(f) => format!(
            "{{\"message\":\"{}\",\"replacement\":\"{}\",\"span\":{}}}",
            escape_json_string(&f.message),
            escape_json_string(&f.replacement),
            resolve_span_json(sm, f.span)
        ),
        None => "null".to_string(),
    }
}

pub fn diagnostic_to_json(sm: Option<&SourceMap>, d: &Diagnostic) -> String {
    let primary_span = d
        .labels
        .iter()
        .find(|l| l.is_primary)
        .or_else(|| d.labels.first())
        .map(|l| l.span)
        .unwrap_or_default();
    let labels_json: Vec<String> = d.labels.iter().map(|l| label_to_json(sm, l)).collect();
    format!(
        "{{\"code\":\"{}\",\"severity\":\"{}\",\"message\":\"{}\",\"span\":{},\"labels\":[{}],\"expected_type\":{},\"found_type\":{},\"suggested_fix\":{},\"help\":{}}}",
        escape_json_string(d.code),
        d.severity.as_str(),
        escape_json_string(&d.message),
        resolve_span_json(sm, primary_span),
        labels_json.join(","),
        opt_str_json(d.expected_type.as_deref()),
        opt_str_json(d.found_type.as_deref()),
        suggested_fix_to_json(sm, d.suggested_fix.as_ref()),
        opt_str_json(d.help.as_deref())
    )
}

pub fn diagnostics_to_json_array(sm: Option<&SourceMap>, diags: &[Diagnostic]) -> String {
    let items: Vec<String> = diags.iter().map(|d| diagnostic_to_json(sm, d)).collect();
    format!("[{}]", items.join(","))
}
