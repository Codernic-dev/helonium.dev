// SPDX-License-Identifier: Apache-2.0

use crate::rt::alloc_rt_str;
use crate::rt::ffi::{read_arg, slice_to_str, write_ret};
use crate::rt::json::parser::parse_json_str;
use crate::rt::json::value::{alloc_json, push_arr, stringify_val, table, upsert_obj, JsonVal};
use crate::rt::RtOp;

fn dispatch_parse_alloc(op: u64, args_ptr: usize) -> Option<u64> {
    let a = |i: usize| read_arg(args_ptr, i);
    match op {
        x if x == RtOp::JsonParse as u64 => {
            Some(parse_json_str(slice_to_str(a(0), a(1))).map(alloc_json).unwrap_or(0))
        }
        x if x == RtOp::JsonNewObj as u64 => Some(alloc_json(JsonVal::Object(Vec::new()))),
        x if x == RtOp::JsonNewArr as u64 => Some(alloc_json(JsonVal::Array(Vec::new()))),
        x if x == RtOp::JsonIsValid as u64 => {
            let g = table().lock().unwrap_or_else(|e| e.into_inner());
            Some(u64::from(!matches!(g.get(a(0) as usize), None | Some(JsonVal::Invalid))))
        }
        _ => None,
    }
}

fn find_field<R>(h: usize, key: &str, f: impl FnOnce(&JsonVal) -> R) -> Option<R> {
    let g = table().lock().unwrap_or_else(|e| e.into_inner());
    match g.get(h) {
        Some(JsonVal::Object(m)) => m.iter().find(|(k, _)| k == key).map(|(_, v)| f(v)),
        _ => None,
    }
}

fn get_str_val(h: usize, key: &str) -> String {
    find_field(h, key, |v| match v {
        JsonVal::Str(s) => s.clone(),
        JsonVal::Int(n) => n.to_string(),
        JsonVal::Float(f) => f.to_string(),
        JsonVal::Bool(b) => b.to_string(),
        _ => String::new(),
    }).unwrap_or_default()
}

fn get_i64_val(h: usize, key: &str) -> u64 {
    find_field(h, key, |v| match v {
        JsonVal::Int(n) => *n,
        JsonVal::Float(f) => *f as i64,
        JsonVal::Str(s) => s.parse().unwrap_or(0),
        JsonVal::Bool(b) => i64::from(*b),
        _ => 0,
    }).unwrap_or(0) as u64
}

fn get_bool_val(h: usize, key: &str) -> u64 {
    find_field(h, key, |v| match v {
        JsonVal::Bool(b) => u64::from(*b),
        JsonVal::Int(n) => u64::from(*n != 0),
        _ => 0,
    }).unwrap_or(0)
}

fn get_f64_val(h: usize, key: &str) -> u64 {
    find_field(h, key, |v| match v {
        JsonVal::Float(f) => f.to_bits(),
        JsonVal::Int(n) => (*n as f64).to_bits(),
        JsonVal::Str(s) => s.parse::<f64>().unwrap_or(0.0).to_bits(),
        _ => 0.0_f64.to_bits(),
    }).unwrap_or_else(|| 0.0_f64.to_bits())
}

fn dispatch_get(op: u64, args_ptr: usize, rets_ptr: usize) -> Option<u64> {
    if !matches!(op, 44..=46 | 57) { return None; }
    let a = |i: usize| read_arg(args_ptr, i);
    let (h, key) = (a(0) as usize, slice_to_str(a(1), a(2)));
    match op {
        x if x == RtOp::JsonGetStr as u64 => {
            let (p, l) = alloc_rt_str(get_str_val(h, key));
            write_ret(rets_ptr, 0, p);
            write_ret(rets_ptr, 1, l);
            Some(0)
        }
        x if x == RtOp::JsonGetI64 as u64 => Some(get_i64_val(h, key)),
        x if x == RtOp::JsonGetBool as u64 => Some(get_bool_val(h, key)),
        x if x == RtOp::JsonGetF64 as u64 => Some(get_f64_val(h, key)),
        _ => None,
    }
}

fn dispatch_set(op: u64, args_ptr: usize) -> Option<u64> {
    if !matches!(op, 47..=50 | 58) { return None; }
    let a = |i: usize| read_arg(args_ptr, i);
    let (h, k) = (a(0) as usize, slice_to_str(a(1), a(2)).to_string());
    match op {
        x if x == RtOp::JsonSetStr as u64 => {
            upsert_obj(h, k, JsonVal::Str(slice_to_str(a(3), a(4)).to_string()));
            Some(0)
        }
        x if x == RtOp::JsonSetI64 as u64 => {
            upsert_obj(h, k, JsonVal::Int(a(3) as i64));
            Some(0)
        }
        x if x == RtOp::JsonSetBool as u64 => {
            upsert_obj(h, k, JsonVal::Bool(a(3) != 0));
            Some(0)
        }
        x if x == RtOp::JsonSetF64 as u64 => {
            upsert_obj(h, k, JsonVal::Float(f64::from_bits(a(3))));
            Some(0)
        }
        x if x == RtOp::JsonSetJson as u64 => {
            let child = table().lock().unwrap_or_else(|e| e.into_inner())
                .get(a(3) as usize).cloned().unwrap_or(JsonVal::Null);
            upsert_obj(h, k, child);
            Some(0)
        }
        _ => None,
    }
}

fn dispatch_push(op: u64, args_ptr: usize) -> Option<u64> {
    if !matches!(op, 51..=53 | 59) { return None; }
    let a = |i: usize| read_arg(args_ptr, i);
    let h = a(0) as usize;
    match op {
        x if x == RtOp::JsonPushStr as u64 => {
            push_arr(h, JsonVal::Str(slice_to_str(a(1), a(2)).to_string()));
            Some(0)
        }
        x if x == RtOp::JsonPushI64 as u64 => {
            push_arr(h, JsonVal::Int(a(1) as i64));
            Some(0)
        }
        x if x == RtOp::JsonPushF64 as u64 => {
            push_arr(h, JsonVal::Float(f64::from_bits(a(1))));
            Some(0)
        }
        x if x == RtOp::JsonPushJson as u64 => {
            let child = table().lock().unwrap_or_else(|e| e.into_inner())
                .get(a(1) as usize).cloned().unwrap_or(JsonVal::Null);
            push_arr(h, child);
            Some(0)
        }
        _ => None,
    }
}

fn dispatch_query(op: u64, args_ptr: usize, rets_ptr: usize) -> u64 {
    let a = |i: usize| read_arg(args_ptr, i);
    match op {
        x if x == RtOp::JsonLen as u64 => {
            let g = table().lock().unwrap_or_else(|e| e.into_inner());
            match g.get(a(0) as usize) {
                Some(JsonVal::Array(items)) => items.len() as u64,
                Some(JsonVal::Object(entries)) => entries.len() as u64,
                _ => 0,
            }
        }
        x if x == RtOp::JsonAt as u64 => {
            let item = {
                let g = table().lock().unwrap_or_else(|e| e.into_inner());
                g.get(a(0) as usize).and_then(|v| match v {
                    JsonVal::Array(items) => items.get(a(1) as usize).cloned(),
                    _ => None,
                })
            };
            item.map(alloc_json).unwrap_or(0)
        }
        x if x == RtOp::JsonStringify as u64 => {
            let s = {
                let g = table().lock().unwrap_or_else(|e| e.into_inner());
                let mut out = String::new();
                if let Some(v) = g.get(a(0) as usize) { stringify_val(v, &mut out); } else { out.push_str("null"); }
                out
            };
            let (p, l) = alloc_rt_str(s);
            write_ret(rets_ptr, 0, p);
            write_ret(rets_ptr, 1, l);
            0
        }
        _ => 0,
    }
}

pub fn dispatch(op: u64, args_ptr: usize, rets_ptr: usize) -> u64 {
    if let Some(res) = dispatch_parse_alloc(op, args_ptr) { return res; }
    if let Some(res) = dispatch_get(op, args_ptr, rets_ptr) { return res; }
    if let Some(res) = dispatch_set(op, args_ptr) { return res; }
    if let Some(res) = dispatch_push(op, args_ptr) { return res; }
    dispatch_query(op, args_ptr, rets_ptr)
}
