// SPDX-License-Identifier: Apache-2.0

use crate::rt::json::{escape_json_string, JsonVal};
use crate::span::{SourceMap, Span};

use super::json_import_helpers::obj_arr;

/// Encodes a `Span` as a compact `[start,end]` JSON array.
pub fn span_to_json(sp: Span) -> String {
    format!("[{},{}]", sp.start, sp.end)
}

fn json_u32(v: &JsonVal) -> Option<u32> {
    match v {
        JsonVal::Int(n) if *n >= 0 => u32::try_from(*n).ok(),
        _ => None,
    }
}

/// Decodes a `Span` from `[start,end]` under `key`, defaulting to `Span::default()` for v1 JSON.
pub fn import_span(v: &JsonVal, key: &str) -> Span {
    let Some(arr) = obj_arr(v, key) else {
        return Span::default();
    };
    let start = arr.first().and_then(json_u32).unwrap_or(0);
    let end = arr.get(1).and_then(json_u32).unwrap_or(0);
    Span::new(start, end)
}

/// Serializes `SourceMap` file ranges so multi-file global spans map back to files.
pub fn files_table_to_json(sm: &SourceMap) -> String {
    let entries: Vec<String> = sm
        .files
        .iter()
        .map(|f| {
            format!(
                "{{\"mod_id\":{},\"name\":\"{}\",\"base_offset\":{},\"end_offset\":{}}}",
                f.mod_id,
                escape_json_string(&f.sf.name),
                f.base_offset,
                f.end_offset
            )
        })
        .collect();
    format!("[{}]", entries.join(","))
}
