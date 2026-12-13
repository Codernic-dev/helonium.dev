// SPDX-License-Identifier: Apache-2.0

pub mod schema;
pub mod tools;
pub mod transport;

use crate::lsp::rpc::{make_error, make_response, parse_rpc_message, RpcMessage};
use crate::rt::json::JsonVal;

use self::schema::{initialize_result_json, tools_list_json};
use self::tools::call_tool_json;
use self::transport::{read_mcp_message, write_mcp_message};

pub struct McpSession {
    pub should_exit: bool,
}

impl Default for McpSession {
    fn default() -> Self {
        Self::new()
    }
}

impl McpSession {
    pub fn new() -> Self {
        Self { should_exit: false }
    }

    fn handle_tools_call(&self, msg: &RpcMessage, id: &JsonVal) -> String {
        let Some(JsonVal::Object(fields)) = msg.params.as_ref() else {
            return make_error(id, -32602, "missing params object");
        };
        let name = fields.iter().find(|(k, _)| k == "name").and_then(|(_, v)| match v {
            JsonVal::Str(s) => Some(s.as_str()),
            _ => None,
        });
        let Some(tool_name) = name else {
            return make_error(id, -32602, "missing tool `name`");
        };
        let args = fields.iter().find(|(k, _)| k == "arguments").map(|(_, v)| v);
        match call_tool_json(tool_name, args) {
            Ok(res) => make_response(id, &res),
            Err(err) => make_error(id, -32601, &err),
        }
    }

    pub fn handle_message(&mut self, raw_json: &str) -> Option<String> {
        let msg = parse_rpc_message(raw_json)?;
        let method = msg.method.as_deref()?;
        if msg.id.is_none() || method == "notifications/initialized" || method == "initialized" {
            return None;
        }
        let id = msg.id.as_ref().unwrap_or(&JsonVal::Null);
        match method {
            "initialize" => Some(make_response(id, &initialize_result_json())),
            "ping" => Some(make_response(id, "{}")),
            "tools/list" => Some(make_response(id, tools_list_json())),
            "tools/call" => Some(self.handle_tools_call(&msg, id)),
            "shutdown" => {
                self.should_exit = true;
                Some(make_response(id, "null"))
            }
            other => Some(make_error(id, -32601, &format!("method not found: {other}"))),
        }
    }
}

pub fn run_stdio() -> i32 {
    let stdin = std::io::stdin();
    let stdout = std::io::stdout();
    let mut reader = stdin.lock();
    let mut writer = stdout.lock();
    let mut session = McpSession::new();
    loop {
        match read_mcp_message(&mut reader) {
            Ok(Some((msg, mode))) => {
                if let Some(resp) = session.handle_message(&msg) {
                    if write_mcp_message(&mut writer, &resp, mode).is_err() {
                        return 1;
                    }
                }
                if session.should_exit {
                    break;
                }
            }
            Ok(None) => break,
            Err(_) => return 1,
        }
    }
    0
}
