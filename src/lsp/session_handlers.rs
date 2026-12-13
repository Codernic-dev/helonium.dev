// SPDX-License-Identifier: Apache-2.0

use crate::rt::json::{escape_json_string, JsonVal};

use super::analysis::*;
use super::params::*;
use super::rpc::*;
use super::semantic_actions::{code_actions_semantic, inlay_hints_semantic};
use super::semantic_complete::complete_semantic;
use super::semantic_nav::{definition_semantic, hover_semantic};
use super::semantic_refs::references_semantic;
use super::session::LspSession;

impl LspSession {
    pub(super) fn handle_hover(&self, msg: &RpcMessage) -> Vec<String> {
        let id = msg.id.as_ref().unwrap_or(&JsonVal::Null);
        let (uri, line, col) = extract_pos(&msg.params);
        let (l, c) = (line.unwrap_or(0), col.unwrap_or(0));
        let h_res = uri.as_deref().and_then(|u| {
            self.snapshot.as_ref().and_then(|s| hover_semantic(s, u, l, c))
                .or_else(|| self.documents.get(u).and_then(|t| hover_at(t, l, c)))
        });
        let json = match h_res {
            Some(h) => format!("{{\"contents\":{{\"kind\":\"markdown\",\"value\":\"{}\"}}}}", escape_json_string(&h)),
            None => "null".to_string(),
        };
        vec![make_response(id, &json)]
    }

    pub(super) fn handle_definition(&self, msg: &RpcMessage) -> Vec<String> {
        let id = msg.id.as_ref().unwrap_or(&JsonVal::Null);
        let (uri, line, col) = extract_pos(&msg.params);
        let (l, c) = (line.unwrap_or(0), col.unwrap_or(0));
        let def = uri.as_deref().and_then(|u| {
            self.snapshot.as_ref().and_then(|s| definition_semantic(s, u, l, c))
                .or_else(|| self.documents.get(u).and_then(|t| definition_at(u, t, l, c)).map(|(du, dl, dc)| (du, dl, dc, dl, dc + 1)))
        });
        let json = match def {
            Some((u, sl, sc, el, ec)) => loc_json(&u, sl, sc, el, ec),
            None => "null".to_string(),
        };
        vec![make_response(id, &json)]
    }

    pub(super) fn handle_references(&self, msg: &RpcMessage) -> Vec<String> {
        let id = msg.id.as_ref().unwrap_or(&JsonVal::Null);
        let (uri, line, col) = extract_pos(&msg.params);
        let locs = match (uri.as_deref(), self.snapshot.as_ref()) {
            (Some(u), Some(s)) => references_semantic(s, u, line.unwrap_or(0), col.unwrap_or(0)),
            _ => Vec::new(),
        };
        let arr: Vec<String> = locs.iter().map(|(u, sl, sc, el, ec)| loc_json(u, *sl, *sc, *el, *ec)).collect();
        vec![make_response(id, &format!("[{}]", arr.join(",")))]
    }

    pub(super) fn handle_completion(&self, msg: &RpcMessage) -> Vec<String> {
        let id = msg.id.as_ref().unwrap_or(&JsonVal::Null);
        let (uri, line, col) = extract_pos(&msg.params);
        let json = if let (Some(u), Some(s)) = (uri.as_deref(), self.snapshot.as_ref()) {
            completions_to_json(&complete_semantic(s, self.root_uri.as_deref(), &self.documents, u, line.unwrap_or(0), col.unwrap_or(0)))
        } else {
            let items = completions_at();
            let arr = items.iter().map(|&it| format!("{{\"label\":\"{it}\",\"kind\":7}}")).collect::<Vec<_>>().join(",");
            format!("{{\"isIncomplete\":false,\"items\":[{arr}]}}")
        };
        vec![make_response(id, &json)]
    }

    pub(super) fn handle_code_action(&self, msg: &RpcMessage) -> Vec<String> {
        let id = msg.id.as_ref().unwrap_or(&JsonVal::Null);
        let (uri, l, c) = extract_range_start(&msg.params);
        let actions = match (uri.as_deref(), self.snapshot.as_ref()) {
            (Some(u), Some(s)) => code_actions_semantic(s, u, l, c),
            _ => Vec::new(),
        };
        vec![make_response(id, &code_actions_to_json(&actions))]
    }

    pub(super) fn handle_inlay_hint(&self, msg: &RpcMessage) -> Vec<String> {
        let id = msg.id.as_ref().unwrap_or(&JsonVal::Null);
        let hints = match (extract_doc_uri(&msg.params).as_deref(), self.snapshot.as_ref()) {
            (Some(u), Some(s)) => inlay_hints_semantic(s, u),
            _ => Vec::new(),
        };
        vec![make_response(id, &inlay_hints_to_json(&hints))]
    }
}
