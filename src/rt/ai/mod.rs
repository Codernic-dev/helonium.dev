// SPDX-License-Identifier: Apache-2.0

pub mod client;
pub mod embeddings;
pub mod models;
pub mod rlvr_scorer;
pub mod safety;
pub mod validation;

use crate::rt::ai::client::run_completion;
use crate::rt::ai::models::dispatch_model_init;
use crate::rt::ai::validation::{strip_markdown_json_fence, validate_required_keys};
use crate::rt::ffi::{read_arg, slice_to_str, write_ret};
use crate::rt::json::{alloc_json, parse_json_str};
use crate::rt::{alloc_rt_str, create_scalar_vec, read_scalar_vec, RtOp};

pub use embeddings::{compute_hash_embedding, cosine_similarity_milli, estimate_tokens};
pub use safety::{is_prompt_safe, sanitize_prompt_str};

fn dispatch_model_analysis(op: u64, args_ptr: usize, rets_ptr: usize) -> Option<u64> {
    if op == RtOp::AiPromptSafe as u64 {
        let s = slice_to_str(read_arg(args_ptr, 0), read_arg(args_ptr, 1));
        return Some(u64::from(is_prompt_safe(s)));
    }
    if op == RtOp::AiSanitizePrompt as u64 {
        let s = slice_to_str(read_arg(args_ptr, 0), read_arg(args_ptr, 1));
        let (p, l) = alloc_rt_str(sanitize_prompt_str(s));
        write_ret(rets_ptr, 0, p);
        write_ret(rets_ptr, 1, l);
        return Some(0);
    }
    if op == RtOp::AiEstimateTokens as u64 {
        let s = slice_to_str(read_arg(args_ptr, 0), read_arg(args_ptr, 1));
        return Some(estimate_tokens(s) as u64);
    }
    if op == RtOp::AiEmbedHash as u64 {
        let s = slice_to_str(read_arg(args_ptr, 0), read_arg(args_ptr, 1));
        let dims = (read_arg(args_ptr, 2) as i64).clamp(4, 1024) as usize;
        return Some(create_scalar_vec(compute_hash_embedding(s, dims)));
    }
    if op == RtOp::AiCosineSim as u64 {
        let v1 = read_scalar_vec(read_arg(args_ptr, 0));
        let v2 = read_scalar_vec(read_arg(args_ptr, 1));
        return Some(cosine_similarity_milli(&v1, &v2) as u64);
    }
    if op == RtOp::AiRlvrScore as u64 {
        let s = slice_to_str(read_arg(args_ptr, 0), read_arg(args_ptr, 1));
        return Some(rlvr_scorer::score_rlvr_source(s));
    }
    None
}

fn dispatch_model_queries(op: u64, args_ptr: usize, rets_ptr: usize) -> u64 {
    if op == RtOp::AiAsk as u64 {
        let h = read_arg(args_ptr, 0) as usize;
        let p = slice_to_str(read_arg(args_ptr, 1), read_arg(args_ptr, 2));
        let (sp, sl) = alloc_rt_str(run_completion(h, None, p, false));
        write_ret(rets_ptr, 0, sp);
        write_ret(rets_ptr, 1, sl);
        return 0;
    }
    if op == RtOp::AiAskSystem as u64 {
        let h = read_arg(args_ptr, 0) as usize;
        let sys = slice_to_str(read_arg(args_ptr, 1), read_arg(args_ptr, 2));
        let usr = slice_to_str(read_arg(args_ptr, 3), read_arg(args_ptr, 4));
        let (sp, sl) = alloc_rt_str(run_completion(h, Some(sys), usr, false));
        write_ret(rets_ptr, 0, sp);
        write_ret(rets_ptr, 1, sl);
        return 0;
    }
    if op == RtOp::AiAskJson as u64 {
        let h = read_arg(args_ptr, 0) as usize;
        let p = slice_to_str(read_arg(args_ptr, 1), read_arg(args_ptr, 2));
        let req_keys = slice_to_str(read_arg(args_ptr, 3), read_arg(args_ptr, 4));
        let raw = run_completion(h, None, p, true);
        let cleaned = strip_markdown_json_fence(raw.trim());
        let Some(val) = parse_json_str(cleaned) else { return 0; };
        if !validate_required_keys(&val, req_keys) { return 0; }
        return alloc_json(val);
    }
    dispatch_model_analysis(op, args_ptr, rets_ptr).unwrap_or(0)
}

pub fn dispatch(op: u64, args_ptr: usize, rets_ptr: usize) -> u64 {
    if let Some(res) = dispatch_model_init(op, args_ptr) {
        return res;
    }
    dispatch_model_queries(op, args_ptr, rets_ptr)
}
