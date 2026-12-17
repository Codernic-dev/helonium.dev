// SPDX-License-Identifier: Apache-2.0

use crate::rt::ffi::{read_arg, slice_to_str, write_ret};
use crate::rt::json::escape_json_string;
use crate::rt::store::{alloc_new_vec, alloc_rt_boxed, alloc_rt_bytes, alloc_rt_str, vecs, VecStore};
use crate::rt::RtOp;

fn dispatch_core_conversions(op: u64, args_ptr: usize, rets_ptr: usize) -> Option<u64> {
    if op == RtOp::StrParseI64 as u64 {
        let s = slice_to_str(read_arg(args_ptr, 0), read_arg(args_ptr, 1));
        return Some(s.trim().parse::<i64>().unwrap_or(0) as u64);
    }
    if op == RtOp::IntToStr as u64 {
        let mut n = read_arg(args_ptr, 0) as i64;
        let mut buf = [0u8; 24];
        let mut pos = buf.len();
        let neg = n < 0;
        let mut v = n.unsigned_abs();
        loop {
            pos -= 1;
            buf[pos] = b'0' + (v % 10) as u8;
            v /= 10;
            if v == 0 { break; }
        }
        if neg { pos -= 1; buf[pos] = b'-'; }
        let _ = &mut n;
        let (p, l) = alloc_rt_bytes(&buf[pos..]);
        write_ret(rets_ptr, 0, p);
        write_ret(rets_ptr, 1, l);
        return Some(0);
    }
    if op == RtOp::BoolToStr as u64 {
        let (p, l) = alloc_rt_str(if read_arg(args_ptr, 0) != 0 { "true" } else { "false" });
        write_ret(rets_ptr, 0, p);
        write_ret(rets_ptr, 1, l);
        return Some(0);
    }
    if op == RtOp::JsonEscapeStr as u64 {
        let s = slice_to_str(read_arg(args_ptr, 0), read_arg(args_ptr, 1));
        let (p, l) = alloc_rt_str(escape_json_string(s));
        write_ret(rets_ptr, 0, p);
        write_ret(rets_ptr, 1, l);
        return Some(0);
    }
    None
}

pub fn dispatch_core_strings(op: u64, args_ptr: usize, rets_ptr: usize) -> u64 {
    if let Some(res) = dispatch_core_conversions(op, args_ptr, rets_ptr) {
        return res;
    }
    let s1 = slice_to_str(read_arg(args_ptr, 0), read_arg(args_ptr, 1));
    if op == RtOp::StrTrim as u64 {
        let trimmed = s1.trim();
        let offset = trimmed.as_ptr() as usize - s1.as_ptr() as usize;
        write_ret(rets_ptr, 0, read_arg(args_ptr, 0) + offset as u64);
        write_ret(rets_ptr, 1, trimmed.len() as u64);
        return 0;
    }
    let s2 = slice_to_str(read_arg(args_ptr, 2), read_arg(args_ptr, 3));
    if op == RtOp::StrConcat as u64 {
        let mut out = Vec::with_capacity(s1.len() + s2.len());
        out.extend_from_slice(s1.as_bytes());
        out.extend_from_slice(s2.as_bytes());
        let (p, l) = alloc_rt_boxed(out.into_boxed_slice());
        write_ret(rets_ptr, 0, p);
        write_ret(rets_ptr, 1, l);
        return 0;
    }
    if op == RtOp::StrEq as u64 { return u64::from(s1 == s2); }
    if op == RtOp::StrContains as u64 { return u64::from(s1.contains(s2)); }
    if op == RtOp::StrStartsWith as u64 { return u64::from(s1.starts_with(s2)); }
    0
}

#[inline(always)]
fn dispatch_vec_read(op: u64, args_ptr: usize, rets_ptr: usize) -> Option<u64> {
    let handle = read_arg(args_ptr, 0) as usize;
    if op == RtOp::VecGetScalar as u64 {
        let idx = read_arg(args_ptr, 1) as usize;
        let g = vecs().lock();
        let val = g.get(handle).and_then(|st| match st {
            VecStore::Scalars(v) => v.get(idx).copied(),
            _ => None,
        }).unwrap_or(0) as u64;
        return Some(val);
    }
    if op == RtOp::VecLen as u64 {
        let g = vecs().lock();
        let len = match g.get(handle) {
            Some(VecStore::Scalars(v)) => v.len() as u64,
            Some(VecStore::Strings(v)) => v.len() as u64,
            _ => 0,
        };
        return Some(len);
    }
    if op == RtOp::VecGetStr as u64 {
        let idx = read_arg(args_ptr, 1) as usize;
        let g = vecs().lock();
        let pair = g.get(handle).and_then(|st| match st {
            VecStore::Strings(v) => v.get(idx).copied(),
            _ => None,
        }).unwrap_or((0, 0));
        write_ret(rets_ptr, 0, pair.0);
        write_ret(rets_ptr, 1, pair.1);
        return Some(0);
    }
    None
}

#[inline(always)]
fn dispatch_vec_mut(op: u64, args_ptr: usize) -> u64 {
    if op == RtOp::VecNew as u64 {
        return alloc_new_vec(read_arg(args_ptr, 0) == 2);
    }
    let handle = read_arg(args_ptr, 0) as usize;
    let mut g = vecs().lock();
    if op == RtOp::VecSetScalar as u64 {
        let idx = read_arg(args_ptr, 1) as usize;
        if let Some(VecStore::Scalars(v)) = g.get_mut(handle) {
            if let Some(slot) = v.get_mut(idx) { *slot = read_arg(args_ptr, 2) as i64; }
        }
        return 0;
    }
    if op == RtOp::VecPushScalar as u64 {
        if !crate::rt::plugin_sandbox::charge_memory(8) { return 0; }
        if let Some(VecStore::Scalars(v)) = g.get_mut(handle) { v.push(read_arg(args_ptr, 1) as i64); }
        return 0;
    }
    if op == RtOp::VecPopScalar as u64 {
        if let Some(VecStore::Scalars(v)) = g.get_mut(handle) { return v.pop().unwrap_or(0) as u64; }
    }
    if op == RtOp::VecPushStr as u64 {
        if !crate::rt::plugin_sandbox::charge_memory(16) { return 0; }
        let s = slice_to_str(read_arg(args_ptr, 1), read_arg(args_ptr, 2)).to_owned();
        let pair = alloc_rt_str(s);
        if let Some(VecStore::Strings(v)) = g.get_mut(handle) { v.push(pair); }
        return 0;
    }
    0
}

#[inline(always)]
pub fn dispatch_core_vecs(op: u64, args_ptr: usize, rets_ptr: usize) -> u64 {
    if op == RtOp::VecSetScalar as u64 || op == RtOp::VecPushScalar as u64 {
        return dispatch_vec_mut(op, args_ptr);
    }
    if let Some(res) = dispatch_vec_read(op, args_ptr, rets_ptr) {
        return res;
    }
    dispatch_vec_mut(op, args_ptr)
}
