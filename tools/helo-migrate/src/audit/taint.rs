// Copyright (c) Tadeop. All rights reserved.
// Direct I/O capability detection and fixed-point call-graph taint propagation.

use std::collections::BTreeSet;
use super::scanner::CrateScanState;
use crate::model::CapabilityFlags;

pub fn record_call_expr(
    call: &syn::ExprCall,
    caps: &mut CapabilityFlags,
    callees: &mut BTreeSet<String>,
) {
    let raw = quote::ToTokens::to_token_stream(&call.func).to_string().replace(' ', "");
    if let Some(last) = raw.rsplit("::").next() {
        callees.insert(last.to_string());
    }
    callees.insert(raw.clone());
    if raw.contains("fs::") || raw.contains("File::") {
        caps.fs = true;
    }
    if raw.contains("http::") || raw.contains("reqwest::") || raw.contains("TcpListener::") || raw.contains("Server::bind") {
        caps.net = true;
    }
    if raw.contains("Connection::open") || raw.contains("Db::open") || raw.contains("sqlx::") {
        caps.db = true;
    }
    if raw.contains("ai::") || raw.contains("AiModel::") {
        caps.ai = true;
    }
}

pub fn record_method_taint(
    mc: &syn::ExprMethodCall,
    caps: &mut CapabilityFlags,
    rewrites: &mut BTreeSet<&'static str>,
    callees: &mut BTreeSet<String>,
) {
    let m = mc.method.to_string();
    callees.insert(m.clone());
    if matches!(m.as_str(), "iter" | "into_iter" | "map" | "filter" | "collect" | "sum" | "fold" | "any" | "all") {
        rewrites.insert("iterator_pipeline_loop");
    }
    if matches!(m.as_str(), "execute" | "query_map" | "query_row" | "exec" | "kv_set" | "kv_get") {
        caps.db = true;
    }
    if matches!(m.as_str(), "read_to_string" | "write_all") {
        caps.fs = true;
    }
    if matches!(m.as_str(), "send" | "post" | "accept" | "respond_json") && m != "send" {
        caps.net = true;
    }
}

pub fn propagate_call_taint(state: &mut CrateScanState) {
    let keys: Vec<String> = state.fn_taint.keys().cloned().collect();
    let mut changed = true;
    let mut rounds = 0usize;
    while changed && rounds < 16 {
        changed = false;
        rounds += 1;
        for caller in &keys {
            let Some(callees) = state.fn_calls.get(caller).cloned() else { continue };
            let mut cur = state.fn_taint.get(caller).copied().unwrap_or_default();
            let before = cur;
            for callee in callees {
                if let Some(t) = lookup_callee_taint(state, &callee) {
                    cur.merge(t);
                }
            }
            if cur != before {
                state.fn_taint.insert(caller.clone(), cur);
                changed = true;
            }
        }
    }
    for audit in &mut state.audits {
        if audit.kind == "fn" {
            if let Some(c) = state.fn_taint.get(&audit.name) {
                audit.capabilities = c.names();
            }
        }
    }
}

fn lookup_callee_taint(state: &CrateScanState, callee: &str) -> Option<CapabilityFlags> {
    if let Some(&c) = state.fn_taint.get(callee) {
        return Some(c);
    }
    let suffix = format!("::{}", callee);
    let mut merged = CapabilityFlags::default();
    let mut found = false;
    for (k, &v) in &state.fn_taint {
        if k.ends_with(&suffix) {
            merged.merge(v);
            found = true;
        }
    }
    if found { Some(merged) } else { None }
}
