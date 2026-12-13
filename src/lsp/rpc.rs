// SPDX-License-Identifier: Apache-2.0

use crate::rt::json::{escape_json_string, parse_json_str, stringify_val, JsonVal};

pub struct RpcMessage {
    pub id: Option<JsonVal>,
    pub method: Option<String>,
    pub params: Option<JsonVal>,
}

fn get_obj_field<'a>(obj: &'a [(String, JsonVal)], key: &str) -> Option<&'a JsonVal> {
    obj.iter().find(|(k, _)| k == key).map(|(_, v)| v)
}

pub fn parse_rpc_message(json_str: &str) -> Option<RpcMessage> {
    let val = parse_json_str(json_str);
    match val {
        Some(JsonVal::Object(fields)) => {
            let id = get_obj_field(&fields, "id").cloned();
            let method = get_obj_field(&fields, "method").and_then(|v| match v {
                JsonVal::Str(s) => Some(s.clone()),
                _ => None,
            });
            let params = get_obj_field(&fields, "params").cloned();
            Some(RpcMessage { id, method, params })
        }
        _ => None,
    }
}

pub fn make_response(id: &JsonVal, result_json: &str) -> String {
    let mut id_str = String::new();
    stringify_val(id, &mut id_str);
    format!("{{\"jsonrpc\":\"2.0\",\"id\":{},\"result\":{}}}", id_str, result_json)
}

pub fn make_notification(method: &str, params_json: &str) -> String {
    format!(
        "{{\"jsonrpc\":\"2.0\",\"method\":\"{}\",\"params\":{}}}",
        method, params_json
    )
}

pub fn make_error(id: &JsonVal, code: i64, msg: &str) -> String {
    let mut id_str = String::new();
    stringify_val(id, &mut id_str);
    format!(
        "{{\"jsonrpc\":\"2.0\",\"id\":{},\"error\":{{\"code\":{},\"message\":\"{}\"}}}}",
        id_str, code, escape_json_string(msg)
    )
}
