// SPDX-License-Identifier: Apache-2.0

use std::cell::RefCell;

use crate::rt::json::escape_json_string;
use crate::span::json_diag::resolve_span_json;
use crate::span::{SourceMap, Span};

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct HoleReport {
    pub span: Span,
    pub expected_type: String,
    pub in_scope: Vec<(String, String)>,
}

thread_local! {
    static LAST_HOLES: RefCell<Vec<HoleReport>> = const { RefCell::new(Vec::new()) };
}

pub fn clear_last_holes() {
    LAST_HOLES.with(|c| c.borrow_mut().clear());
}

pub fn record_hole(report: HoleReport) {
    LAST_HOLES.with(|c| c.borrow_mut().push(report));
}

pub fn take_last_holes() -> Vec<HoleReport> {
    LAST_HOLES.with(|c| std::mem::take(&mut *c.borrow_mut()))
}

pub fn hole_to_json(h: &HoleReport, sm: Option<&SourceMap>) -> String {
    let scope_items: Vec<String> = h
        .in_scope
        .iter()
        .map(|(n, ty)| {
            format!(
                "{{\"name\":\"{}\",\"type\":\"{}\"}}",
                escape_json_string(n),
                escape_json_string(ty)
            )
        })
        .collect();
    format!(
        "{{\"span\":{},\"expected_type\":\"{}\",\"in_scope\":[{}]}}",
        resolve_span_json(sm, h.span),
        escape_json_string(&h.expected_type),
        scope_items.join(",")
    )
}

pub fn holes_to_json(holes: &[HoleReport], sm: Option<&SourceMap>) -> String {
    let items: Vec<String> = holes.iter().map(|h| hole_to_json(h, sm)).collect();
    format!("[{}]", items.join(","))
}
