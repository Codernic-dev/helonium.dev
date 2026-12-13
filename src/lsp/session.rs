// SPDX-License-Identifier: Apache-2.0

use std::collections::HashMap;

use crate::rt::json::{escape_json_string, JsonVal};

use super::analysis::*;
use super::params::*;
use super::rpc::*;
use super::workspace::WorkspaceSnapshot;

pub struct LspSession {
    pub documents: HashMap<String, String>,
    pub root_uri: Option<String>,
    pub snapshot: Option<WorkspaceSnapshot>,
    pub should_exit: bool,
    pub is_initialized: bool,
}

impl Default for LspSession {
    fn default() -> Self {
        Self::new()
    }
}

impl LspSession {
    pub fn new() -> Self {
        Self {
            documents: HashMap::new(),
            root_uri: None,
            snapshot: None,
            should_exit: false,
            is_initialized: false,
        }
    }

    pub fn should_exit(&self) -> bool {
        self.should_exit
    }

    fn refresh_snapshot(&mut self) {
        if !self.documents.is_empty() || self.root_uri.is_some() {
            self.snapshot = Some(WorkspaceSnapshot::build(self.root_uri.as_deref(), &self.documents));
        }
    }

    pub fn handle_message(&mut self, json_msg: &str) -> Vec<String> {
        let Some(msg) = parse_rpc_message(json_msg) else { return Vec::new() };
        let Some(method) = msg.method.as_deref() else { return Vec::new() };
        match method {
            "initialize" => self.handle_initialize(&msg),
            "initialized" => Vec::new(),
            "textDocument/didOpen" => self.handle_did_open(&msg),
            "textDocument/didChange" => self.handle_did_change(&msg),
            "textDocument/didSave" => self.handle_did_save(&msg),
            "textDocument/didClose" => self.handle_did_close(&msg),
            "textDocument/hover" => self.handle_hover(&msg),
            "textDocument/definition" => self.handle_definition(&msg),
            "textDocument/references" => self.handle_references(&msg),
            "textDocument/completion" => self.handle_completion(&msg),
            "textDocument/codeAction" => self.handle_code_action(&msg),
            "textDocument/inlayHint" => self.handle_inlay_hint(&msg),
            "textDocument/formatting" => self.handle_formatting(&msg),
            "shutdown" => self.handle_shutdown(&msg),
            "exit" => { self.should_exit = true; Vec::new() }
            _ => Vec::new(),
        }
    }

    fn handle_initialize(&mut self, msg: &RpcMessage) -> Vec<String> {
        self.is_initialized = true;
        self.root_uri = extract_root_uri(&msg.params);
        if self.root_uri.is_some() { self.refresh_snapshot(); }
        let id = msg.id.as_ref().unwrap_or(&JsonVal::Null);
        let res = "{\"capabilities\":{\"textDocumentSync\":1,\"hoverProvider\":true,\"definitionProvider\":true,\"referencesProvider\":true,\"codeActionProvider\":true,\"inlayHintProvider\":true,\"documentFormattingProvider\":true,\"completionProvider\":{\"resolveProvider\":false,\"triggerCharacters\":[\".\",\":\"]}}}";
        vec![make_response(id, res)]
    }

    fn publish_for_uri(&self, u: &str, text: Option<&str>) -> Vec<String> {
        if let Some(snap) = &self.snapshot {
            let diags = snap.diagnostics_for_uri(u);
            if !diags.is_empty() || self.root_uri.is_some() {
                return vec![publish_diagnostics_json(u, &diags)];
            }
        }
        text.map(|t| vec![publish_diagnostics_json(u, &check_document(t))]).unwrap_or_default()
    }

    fn handle_did_open(&mut self, msg: &RpcMessage) -> Vec<String> {
        let (uri, text) = extract_doc_uri_and_text(&msg.params);
        if let (Some(u), Some(t)) = (uri, text) {
            self.documents.insert(u.clone(), t.clone());
            self.refresh_snapshot();
            return self.publish_for_uri(&u, Some(&t));
        }
        Vec::new()
    }

    fn handle_did_change(&mut self, msg: &RpcMessage) -> Vec<String> {
        let (uri, text) = extract_change_uri_and_text(&msg.params);
        if let (Some(u), Some(t)) = (uri, text) {
            self.documents.insert(u.clone(), t.clone());
            self.refresh_snapshot();
            return self.publish_for_uri(&u, Some(&t));
        }
        Vec::new()
    }

    fn handle_did_save(&mut self, msg: &RpcMessage) -> Vec<String> {
        if let Some(u) = extract_doc_uri(&msg.params) {
            self.refresh_snapshot();
            let t = self.documents.get(&u).map(|s| s.as_str());
            return self.publish_for_uri(&u, t);
        }
        Vec::new()
    }

    fn handle_did_close(&mut self, msg: &RpcMessage) -> Vec<String> {
        if let Some(u) = extract_doc_uri(&msg.params) {
            self.documents.remove(&u);
            self.refresh_snapshot();
            return self.publish_for_uri(&u, None);
        }
        Vec::new()
    }

    fn handle_formatting(&self, msg: &RpcMessage) -> Vec<String> {
        let id = msg.id.as_ref().unwrap_or(&JsonVal::Null);
        let uri = extract_doc_uri(&msg.params);
        let formatted = uri.and_then(|u| self.documents.get(&u)).and_then(|t| crate::fmt::format_source(t).ok());
        let json = match formatted {
            Some(f) => format!(
                "[{{\"range\":{{\"start\":{{\"line\":0,\"character\":0}},\"end\":{{\"line\":99999,\"character\":0}}}},\"newText\":\"{}\"}}]",
                escape_json_string(&f)
            ),
            None => "[]".to_string(),
        };
        vec![make_response(id, &json)]
    }

    fn handle_shutdown(&self, msg: &RpcMessage) -> Vec<String> {
        let id = msg.id.as_ref().unwrap_or(&JsonVal::Null);
        vec![make_response(id, "null")]
    }
}
