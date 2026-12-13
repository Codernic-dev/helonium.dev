// SPDX-License-Identifier: Apache-2.0

use std::sync::{Mutex, OnceLock};

use crate::rt::ffi::{read_arg, slice_to_str};
use crate::rt::RtOp;

#[derive(Clone, Debug)]
pub struct AiModelInstance {
    pub endpoint_url: String,
    pub model_name: String,
    pub api_key: String,
    pub ockham_enabled: bool,
}

static AI_MODELS: OnceLock<Mutex<Vec<Option<AiModelInstance>>>> = OnceLock::new();

pub fn models() -> &'static Mutex<Vec<Option<AiModelInstance>>> {
    AI_MODELS.get_or_init(|| {
        let mut v = Vec::with_capacity(16);
        v.push(None);
        Mutex::new(v)
    })
}

pub fn default_ai_completions_url() -> String {
    if let Ok(url) = std::env::var("HELO_AI_BASE_URL") {
        if !url.is_empty() { return url; }
    }
    if let Ok(url) = std::env::var("AI_GATEWAY_URL") {
        if !url.is_empty() { return url; }
    }
    let host = std::env::var("HELO_AI_HOST").unwrap_or_default();
    let path = std::env::var("HELO_AI_PATH").unwrap_or_default();
    if !host.is_empty() {
        format!("{}/{}", host.trim_end_matches('/'), path.trim_start_matches('/'))
    } else {
        String::new()
    }
}

pub fn register_model(endpoint_url: String, model_name: String, api_key: String) -> u64 {
    let mut g = models().lock().unwrap_or_else(|e| e.into_inner());
    let id = g.len() as u64;
    g.push(Some(AiModelInstance {
        endpoint_url,
        model_name,
        api_key,
        ockham_enabled: false,
    }));
    id
}

pub fn dispatch_secret_models(op: u64, args_ptr: usize) -> Option<u64> {
    if op == RtOp::AiOpenAiSecret as u64 || op == RtOp::AiGeminiSecret as u64 {
        let model = slice_to_str(read_arg(args_ptr, 0), read_arg(args_ptr, 1)).to_owned();
        let key = crate::rt::receipt::expose_secret(read_arg(args_ptr, 2));
        return Some(register_model(default_ai_completions_url(), model, key));
    }
    if op == RtOp::AiEndpointSecret as u64 {
        let url = slice_to_str(read_arg(args_ptr, 0), read_arg(args_ptr, 1)).to_owned();
        let model = slice_to_str(read_arg(args_ptr, 2), read_arg(args_ptr, 3)).to_owned();
        let key = crate::rt::receipt::expose_secret(read_arg(args_ptr, 4));
        return Some(register_model(url, model, key));
    }
    if op == RtOp::AiEnableOckham as u64 {
        let h = read_arg(args_ptr, 0) as usize;
        let enabled = read_arg(args_ptr, 1) != 0;
        let mut g = models().lock().unwrap_or_else(|e| e.into_inner());
        if let Some(Some(inst)) = g.get_mut(h) {
            inst.ockham_enabled = enabled;
        }
        return Some(0);
    }
    None
}

pub fn dispatch_model_init(op: u64, args_ptr: usize) -> Option<u64> {
    if op == RtOp::AiModelOpenAi as u64 || op == RtOp::AiModelGemini as u64 {
        let model = slice_to_str(read_arg(args_ptr, 0), read_arg(args_ptr, 1)).to_owned();
        let key = slice_to_str(read_arg(args_ptr, 2), read_arg(args_ptr, 3)).to_owned();
        return Some(register_model(default_ai_completions_url(), model, key));
    }
    if op == RtOp::AiModelEndpoint as u64 {
        let url = slice_to_str(read_arg(args_ptr, 0), read_arg(args_ptr, 1)).to_owned();
        let model = slice_to_str(read_arg(args_ptr, 2), read_arg(args_ptr, 3)).to_owned();
        let key = slice_to_str(read_arg(args_ptr, 4), read_arg(args_ptr, 5)).to_owned();
        return Some(register_model(url, model, key));
    }
    dispatch_secret_models(op, args_ptr)
}
