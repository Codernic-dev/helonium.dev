// SPDX-License-Identifier: Apache-2.0

use std::collections::HashMap;
use std::fs::{self, OpenOptions};
use std::io::Write;
use std::sync::{Mutex, OnceLock};

use crate::blake3::hash_hex;
use crate::rt::ffi::{read_arg, slice_to_str, write_ret};
use crate::rt::json::{alloc_json, escape_json_string, parse_json_str, JsonVal};
use crate::rt::store::alloc_rt_str;
use crate::rt::RtOp;

#[derive(Default)]
struct TarBudgetState {
    record_path: Option<String>,
    replay_map: HashMap<String, String>,
    trace_chain: String,
    steps: u64,
    tokens_left: i64,
    fuel_left: i64,
    depth_left: i64,
}

static TAR_STATE: OnceLock<Mutex<TarBudgetState>> = OnceLock::new();

fn tar_state() -> &'static Mutex<TarBudgetState> {
    TAR_STATE.get_or_init(|| {
        let mut st = TarBudgetState {
            tokens_left: i64::MAX,
            fuel_left: i64::MAX,
            depth_left: 64,
            trace_chain: hash_hex(b"helonium-tar-v1-genesis"),
            ..Default::default()
        };
        if let Ok(rec) = std::env::var("HELO_TAR_RECORD") {
            if !rec.trim().is_empty() { st.record_path = Some(rec); }
        }
        if let Ok(rep) = std::env::var("HELO_TAR_REPLAY") {
            let _ = load_replay_into(&mut st, &rep);
        }
        Mutex::new(st)
    })
}

fn load_replay_into(st: &mut TarBudgetState, path: &str) -> bool {
    let Ok(txt) = fs::read_to_string(path) else { return false; };
    for line in txt.lines().filter(|l| !l.trim().is_empty()) {
        if let Some(JsonVal::Object(fields)) = parse_json_str(line) {
            let get = |k: &str| fields.iter().find(|(fk, _)| fk == k).and_then(|(_, v)| match v {
                JsonVal::Str(s) => Some(s.clone()),
                _ => None,
            });
            if let (Some(kind), Some(inp), Some(out)) = (get("kind"), get("input"), get("output")) {
                st.replay_map.insert(format!("{kind}\0{inp}"), out);
            }
        }
    }
    true
}

pub fn tar_record(kind: &str, input: &str, output: &str) -> String {
    let mut g = tar_state().lock().unwrap_or_else(|e| e.into_inner());
    g.steps += 1;
    let payload = format!("{}:{}:{}:{}:{}", g.trace_chain, g.steps, kind, input, output);
    g.trace_chain = hash_hex(payload.as_bytes());
    let chain = g.trace_chain.clone();
    if let Some(path) = g.record_path.clone() {
        let line = format!(
            "{{\"step\":{},\"kind\":\"{}\",\"input\":\"{}\",\"output\":\"{}\",\"hash\":\"{}\"}}\n",
            g.steps, escape_json_string(kind), escape_json_string(input), escape_json_string(output), chain
        );
        if let Ok(mut f) = OpenOptions::new().create(true).append(true).open(path) {
            let _ = f.write_all(line.as_bytes());
        }
    }
    chain
}

pub fn tar_replay(kind: &str, input: &str) -> Option<String> {
    let g = tar_state().lock().unwrap_or_else(|e| e.into_inner());
    g.replay_map.get(&format!("{kind}\0{input}")).cloned()
}

pub fn current_tar_hash() -> String {
    tar_state().lock().unwrap_or_else(|e| e.into_inner()).trace_chain.clone()
}

pub fn budget_enter(tokens: i64, fuel: i64, max_depth: i64) -> bool {
    let mut g = tar_state().lock().unwrap_or_else(|e| e.into_inner());
    if g.depth_left <= 0 || tokens <= 0 || fuel <= 0 { return false; }
    g.tokens_left = g.tokens_left.min(tokens);
    g.fuel_left = g.fuel_left.min(fuel);
    g.depth_left = g.depth_left.min(max_depth) - 1;
    true
}

pub fn budget_consume(tokens: i64, fuel: i64) -> bool {
    let mut g = tar_state().lock().unwrap_or_else(|e| e.into_inner());
    if tokens < 0 || fuel < 0 || g.tokens_left < tokens || g.fuel_left < fuel {
        return false;
    }
    g.tokens_left -= tokens;
    g.fuel_left -= fuel;
    true
}

fn budget_remaining_json() -> u64 {
    let g = tar_state().lock().unwrap_or_else(|e| e.into_inner());
    let obj = vec![
        ("tokens_left".to_string(), JsonVal::Int(g.tokens_left)),
        ("fuel_left".to_string(), JsonVal::Int(g.fuel_left)),
        ("depth_left".to_string(), JsonVal::Int(g.depth_left)),
        ("steps".to_string(), JsonVal::Int(g.steps as i64)),
    ];
    alloc_json(JsonVal::Object(obj))
}

fn dispatch_tar_str(op: u64, args_ptr: usize, rets_ptr: usize) -> Option<u64> {
    let a = |i: usize| read_arg(args_ptr, i);
    let out = match op {
        x if x == RtOp::AiTarRecord as u64 => {
            tar_record(slice_to_str(a(0), a(1)), slice_to_str(a(2), a(3)), slice_to_str(a(4), a(5)))
        }
        x if x == RtOp::AiTarReplay as u64 => {
            tar_replay(slice_to_str(a(0), a(1)), slice_to_str(a(2), a(3))).unwrap_or_default()
        }
        x if x == RtOp::AiTarHash as u64 => current_tar_hash(),
        _ => return None,
    };
    let (p, l) = alloc_rt_str(out);
    write_ret(rets_ptr, 0, p);
    write_ret(rets_ptr, 1, l);
    Some(0)
}

pub fn dispatch_tar_and_budget(op: u64, args_ptr: usize, rets_ptr: usize) -> Option<u64> {
    if let Some(r) = dispatch_tar_str(op, args_ptr, rets_ptr) { return Some(r); }
    let a = |i: usize| read_arg(args_ptr, i);
    match op {
        x if x == RtOp::AiTarStartRecord as u64 => {
            let p = slice_to_str(a(0), a(1)).to_string();
            let _ = fs::write(&p, "");
            tar_state().lock().unwrap_or_else(|e| e.into_inner()).record_path = Some(p);
            Some(1)
        }
        x if x == RtOp::AiTarStartReplay as u64 => {
            let mut g = tar_state().lock().unwrap_or_else(|e| e.into_inner());
            Some(u64::from(load_replay_into(&mut g, slice_to_str(a(0), a(1)))))
        }
        x if x == RtOp::AiBudgetEnter as u64 => Some(u64::from(budget_enter(a(0) as i64, a(1) as i64, a(2) as i64))),
        x if x == RtOp::AiBudgetConsume as u64 => Some(u64::from(budget_consume(a(0) as i64, a(1) as i64))),
        x if x == RtOp::AiBudgetRemaining as u64 => Some(budget_remaining_json()),
        _ => None,
    }
}
