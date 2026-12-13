// SPDX-License-Identifier: Apache-2.0

use crate::rt::json::{escape_json_string, JsonVal};
use super::analysis::LspDiagnostic;
use super::rpc::make_notification;
use super::semantic_actions::CodeActionItem;
use super::semantic_complete::CompletionItem;

pub fn extract_doc_uri(params: &Option<JsonVal>) -> Option<String> {
    if let Some(JsonVal::Object(fields)) = params {
        if let Some((_, JsonVal::Object(doc))) = fields.iter().find(|(k, _)| k == "textDocument") {
            if let Some((_, JsonVal::Str(u))) = doc.iter().find(|(k, _)| k == "uri") {
                return Some(u.clone());
            }
        }
    }
    None
}

pub fn extract_doc_uri_and_text(params: &Option<JsonVal>) -> (Option<String>, Option<String>) {
    if let Some(JsonVal::Object(fields)) = params {
        if let Some((_, JsonVal::Object(doc))) = fields.iter().find(|(k, _)| k == "textDocument") {
            let u = doc.iter().find(|(k, _)| k == "uri").and_then(|(_, v)| match v {
                JsonVal::Str(s) => Some(s.clone()),
                _ => None,
            });
            let t = doc.iter().find(|(k, _)| k == "text").and_then(|(_, v)| match v {
                JsonVal::Str(s) => Some(s.clone()),
                _ => None,
            });
            return (u, t);
        }
    }
    (None, None)
}

pub fn extract_change_uri_and_text(params: &Option<JsonVal>) -> (Option<String>, Option<String>) {
    let uri = extract_doc_uri(params);
    if let Some(JsonVal::Object(fields)) = params {
        if let Some((_, JsonVal::Array(changes))) = fields.iter().find(|(k, _)| k == "contentChanges") {
            if let Some(JsonVal::Object(first)) = changes.first() {
                if let Some((_, JsonVal::Str(t))) = first.iter().find(|(k, _)| k == "text") {
                    return (uri, Some(t.clone()));
                }
            }
        }
    }
    (uri, None)
}

pub fn extract_pos(params: &Option<JsonVal>) -> (Option<String>, Option<u32>, Option<u32>) {
    let uri = extract_doc_uri(params);
    if let Some(JsonVal::Object(fields)) = params {
        if let Some((_, JsonVal::Object(pos))) = fields.iter().find(|(k, _)| k == "position") {
            let line = pos.iter().find(|(k, _)| k == "line").and_then(|(_, v)| match v {
                JsonVal::Int(i) => Some(*i as u32),
                _ => None,
            });
            let col = pos.iter().find(|(k, _)| k == "character").and_then(|(_, v)| match v {
                JsonVal::Int(i) => Some(*i as u32),
                _ => None,
            });
            return (uri, line, col);
        }
    }
    (uri, None, None)
}

pub fn publish_diagnostics_json(uri: &str, diags: &[LspDiagnostic]) -> String {
    let d_json = diags.iter().map(|d| {
        format!(
            "{{\"range\":{{\"start\":{{\"line\":{},\"character\":{}}},\"end\":{{\"line\":{},\"character\":{}}}}},\"severity\":1,\"code\":\"{}\",\"source\":\"helonium\",\"message\":\"{}\"}}",
            d.line, d.character, d.end_line, d.end_char, d.code, escape_json_string(&d.message)
        )
    }).collect::<Vec<_>>().join(",");
    let params = format!("{{\"uri\":\"{}\",\"diagnostics\":[{}]}}", uri, d_json);
    make_notification("textDocument/publishDiagnostics", &params)
}

pub fn extract_root_uri(params: &Option<JsonVal>) -> Option<String> {
    let Some(JsonVal::Object(fields)) = params else { return None };
    if let Some((_, JsonVal::Array(folders))) = fields.iter().find(|(k, _)| k == "workspaceFolders") {
        if let Some(JsonVal::Object(f0)) = folders.first() {
            if let Some((_, JsonVal::Str(u))) = f0.iter().find(|(k, _)| k == "uri") {
                return Some(u.clone());
            }
        }
    }
    fields.iter().find(|(k, _)| k == "rootUri").and_then(|(_, v)| match v {
        JsonVal::Str(s) => Some(s.clone()),
        _ => None,
    })
}

pub fn extract_range_start(params: &Option<JsonVal>) -> (Option<String>, u32, u32) {
    let uri = extract_doc_uri(params);
    if let Some(JsonVal::Object(fields)) = params {
        if let Some((_, JsonVal::Object(rng))) = fields.iter().find(|(k, _)| k == "range") {
            if let Some((_, JsonVal::Object(st))) = rng.iter().find(|(k, _)| k == "start") {
                let l = st.iter().find(|(k, _)| k == "line").and_then(|(_, v)| match v { JsonVal::Int(i) => Some(*i as u32), _ => None }).unwrap_or(0);
                let c = st.iter().find(|(k, _)| k == "character").and_then(|(_, v)| match v { JsonVal::Int(i) => Some(*i as u32), _ => None }).unwrap_or(0);
                return (uri, l, c);
            }
        }
    }
    (uri, 0, 0)
}

pub fn loc_json(u: &str, sl: u32, sc: u32, el: u32, ec: u32) -> String {
    format!(
        "{{\"uri\":\"{}\",\"range\":{{\"start\":{{\"line\":{},\"character\":{}}},\"end\":{{\"line\":{},\"character\":{}}}}}}}",
        escape_json_string(u), sl, sc, el.max(sl), ec.max(sc + 1)
    )
}

pub fn completions_to_json(items: &[CompletionItem]) -> String {
    let items_json = items.iter().map(|it| {
        let det = it.detail.as_ref().map(|d| format!(",\"detail\":\"{}\"", escape_json_string(d))).unwrap_or_default();
        format!("{{\"label\":\"{}\",\"kind\":{}{}}}", escape_json_string(&it.label), it.kind, det)
    }).collect::<Vec<_>>().join(",");
    format!("{{\"isIncomplete\":false,\"items\":[{items_json}]}}")
}

pub fn code_actions_to_json(items: &[CodeActionItem]) -> String {
    let arr = items.iter().map(|a| {
        format!(
            "{{\"title\":\"{}\",\"kind\":\"quickfix\",\"edit\":{{\"changes\":{{\"{}\":[{{\"range\":{{\"start\":{{\"line\":{},\"character\":{}}},\"end\":{{\"line\":{},\"character\":{}}}}},\"newText\":\"{}\"}}]}}}}}}",
            escape_json_string(&a.title), escape_json_string(&a.uri),
            a.start_line, a.start_char, a.end_line, a.end_char, escape_json_string(&a.new_text)
        )
    }).collect::<Vec<_>>().join(",");
    format!("[{arr}]")
}

pub fn inlay_hints_to_json(hints: &[(u32, u32, String)]) -> String {
    let arr = hints.iter().map(|(l, c, lbl)| {
        format!(
            "{{\"position\":{{\"line\":{l},\"character\":{c}}},\"label\":\"{}\",\"kind\":1}}",
            escape_json_string(lbl)
        )
    }).collect::<Vec<_>>().join(",");
    format!("[{arr}]")
}
