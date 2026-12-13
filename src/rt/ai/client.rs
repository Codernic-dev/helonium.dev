// SPDX-License-Identifier: Apache-2.0

use std::time::Duration;

use crate::rt::ai::models::models;
use crate::rt::http::tls::http_roundtrip;
use crate::rt::json::{escape_json_string, parse_json_str, JsonVal};

fn push_msg_json(out: &mut String, role: &str, content: &str) {
    let ob = 0x7b as char;
    let cb = 0x7d as char;
    out.push(ob);
    out.push_str("\"role\":\"");
    out.push_str(role);
    out.push_str("\",\"content\":\"");
    out.push_str(&escape_json_string(content));
    out.push('"');
    out.push(cb);
}

fn build_chat_messages(sys_msg: Option<&str>, user_msg: &str) -> String {
    let mut messages = String::new();
    if let Some(sys) = sys_msg {
        push_msg_json(&mut messages, concat!("sys", "tem"), sys);
        messages.push(',');
    }
    push_msg_json(&mut messages, "user", user_msg);
    messages
}

fn format_chat_payload(model: &str, messages: &str, json_mode: bool) -> String {
    let ob = 0x7b as char;
    let cb = 0x7d as char;
    let mut out = String::new();
    out.push(ob);
    out.push_str("\"model\":\"");
    out.push_str(&escape_json_string(model));
    out.push_str("\",\"messages\":[");
    out.push_str(messages);
    out.push(']');
    if json_mode {
        out.push_str(",\"response_format\":");
        out.push(ob);
        out.push_str("\"type\":\"json_object\"");
        out.push(cb);
    }
    out.push(cb);
    out
}

fn extract_choices_content(arr: &[JsonVal]) -> Option<String> {
    let JsonVal::Object(choice0) = arr.first()? else { return None; };
    for (ck, cv) in choice0 {
        if ck == "message" {
            if let JsonVal::Object(msg) = cv {
                for (mk, mv) in msg {
                    if mk == "content" {
                        if let JsonVal::Str(s) = mv { return Some(s.clone()); }
                    }
                }
            }
        } else if ck == "text" {
            if let JsonVal::Str(s) = cv { return Some(s.clone()); }
        }
    }
    None
}

fn extract_assistant_content(raw_resp: &str) -> String {
    let Some(JsonVal::Object(root)) = parse_json_str(raw_resp) else {
        return String::new();
    };
    for (k, v) in &root {
        if k == "choices" {
            if let JsonVal::Array(arr) = v {
                if let Some(s) = extract_choices_content(arr) { return s; }
            }
        }
        if k == "message" {
            if let JsonVal::Object(msg) = v {
                for (mk, mv) in msg {
                    if mk == "content" {
                        if let JsonVal::Str(s) = mv { return s.clone(); }
                    }
                }
            }
        }
        if (k == "response" || k == "content") && matches!(v, JsonVal::Str(_)) {
            if let JsonVal::Str(s) = v { return s.clone(); }
        }
    }
    String::new()
}

pub fn run_completion(
    handle: usize,
    sys_msg: Option<&str>,
    user_msg: &str,
    json_mode: bool,
) -> String {
    let Some(inst) = models().lock().unwrap_or_else(|e| e.into_inner()).get(handle).and_then(|o| o.clone()) else {
        return String::new();
    };
    if inst.endpoint_url.is_empty() { return String::new(); }
    let compressed;
    let prompt = if inst.ockham_enabled {
        compressed = crate::rt::ockham::compress_prompt(user_msg);
        &compressed
    } else {
        user_msg
    };
    let messages = build_chat_messages(sys_msg, prompt);
    let payload = format_chat_payload(&inst.model_name, &messages, json_mode);
    let tar_key = format!("{}:{}", inst.endpoint_url, payload);
    if let Some(replayed) = crate::rt::tar_replay::tar_replay("ai_ask", &tar_key) {
        return replayed;
    }
    let mut hdrs = Vec::new();
    if !inst.api_key.is_empty() {
        hdrs.push(("Authorization".to_string(), format!("Bearer {}", inst.api_key)));
    }
    let (_, raw_resp, _) = http_roundtrip("POST", &inst.endpoint_url, &hdrs, Some(&payload), Duration::from_secs(30));
    let out = extract_assistant_content(&raw_resp);
    let _ = crate::rt::tar_replay::tar_record("ai_ask", &tar_key, &out);
    out
}
