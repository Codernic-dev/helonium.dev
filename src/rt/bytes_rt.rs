// SPDX-License-Identifier: Apache-2.0

use crate::rt::ffi::{read_arg, slice_to_str, write_ret};
use crate::rt::store::alloc_rt_str;
use crate::rt::RtOp;

pub use crate::rt::bytes_store::{
    alloc_bytes_buf, read_bytes_buf, with_bytes_buf, with_bytes_buf_mut,
};

fn hex_digit(b: u8) -> Option<u8> {
    match b {
        b'0'..=b'9' => Some(b - b'0'),
        b'a'..=b'f' => Some(b - b'a' + 10),
        b'A'..=b'F' => Some(b - b'A' + 10),
        _ => None,
    }
}

pub fn parse_hex_bytes(raw: &str) -> Vec<u8> {
    let s = raw.trim();
    let s = s.strip_prefix("0x").or_else(|| s.strip_prefix("0X")).unwrap_or(s);
    let bytes: Vec<u8> = s.bytes().filter(|b| !b.is_ascii_whitespace()).collect();
    if !bytes.len().is_multiple_of(2) {
        return Vec::new();
    }
    let mut out = Vec::with_capacity(bytes.len() / 2);
    for chunk in bytes.as_chunks::<2>().0 {
        let (Some(hi), Some(lo)) = (hex_digit(chunk[0]), hex_digit(chunk[1])) else {
            return Vec::new();
        };
        out.push((hi << 4) | lo);
    }
    out
}

pub fn bytes_to_hex(bytes: &[u8]) -> String {
    let mut s = String::with_capacity(bytes.len() * 2);
    for &b in bytes {
        use std::fmt::Write;
        let _ = write!(s, "{:02x}", b);
    }
    s
}

fn slice_bytes(buf: &[u8], raw_start: u64, raw_end: u64) -> Vec<u8> {
    let s = (raw_start as i64).max(0) as usize;
    let e = (raw_end as i64).max(0) as usize;
    let start = s.min(buf.len());
    let end = e.min(buf.len()).max(start);
    buf[start..end].to_vec()
}

fn dispatch_create(op: u64, args_ptr: usize) -> Option<u64> {
    let a = |i: usize| read_arg(args_ptr, i);
    match op {
        x if x == RtOp::BytesNew as u64 => Some(alloc_bytes_buf(Vec::new())),
        x if x == RtOp::BytesWithCap as u64 => {
            let cap = (a(0) as i64).max(0) as usize;
            if !crate::rt::plugin_sandbox::charge_memory(cap) {
                return Some(0);
            }
            Some(alloc_bytes_buf(Vec::with_capacity(cap)))
        }
        x if x == RtOp::BytesFromStr as u64 => {
            let s = slice_to_str(a(0), a(1));
            if crate::rt::plugin_sandbox::tick_fuel(1 + s.len() as i64 / 64) == 0 { return Some(0); }
            Some(alloc_bytes_buf(s.as_bytes().to_vec()))
        }
        x if x == RtOp::BytesFromHex as u64 => {
            let s = slice_to_str(a(0), a(1));
            if crate::rt::plugin_sandbox::tick_fuel(1 + s.len() as i64 / 64) == 0 { return Some(0); }
            Some(alloc_bytes_buf(parse_hex_bytes(s)))
        }
        x if x == RtOp::BytesClone as u64 => {
            let buf = read_bytes_buf(a(0));
            if crate::rt::plugin_sandbox::tick_fuel(1 + buf.len() as i64 / 64) == 0 { return Some(0); }
            Some(alloc_bytes_buf(buf))
        }
        _ => None,
    }
}

fn dispatch_inspect(op: u64, args_ptr: usize) -> Option<u64> {
    let a = |i: usize| read_arg(args_ptr, i);
    match op {
        x if x == RtOp::BytesLen as u64 => {
            Some(with_bytes_buf(a(0), |b| b.len() as u64).unwrap_or(0))
        }
        x if x == RtOp::BytesIsEmpty as u64 => {
            Some(with_bytes_buf(a(0), |b| u64::from(b.is_empty())).unwrap_or(1))
        }
        x if x == RtOp::BytesGet as u64 => {
            let idx = a(1) as usize;
            Some(with_bytes_buf(a(0), |b| {
                b.get(idx).map(|&byte| byte as i64).unwrap_or(-1) as u64
            }).unwrap_or(-1i64 as u64))
        }
        x if x == RtOp::BytesSlice as u64 => {
            let chunk = with_bytes_buf(a(0), |b| {
                let c = slice_bytes(b, a(1), a(2));
                if crate::rt::plugin_sandbox::tick_fuel(1 + c.len() as i64 / 64) == 0 { return Vec::new(); }
                c
            }).unwrap_or_default();
            Some(alloc_bytes_buf(chunk))
        }
        _ => None,
    }
}

fn dispatch_mutate(op: u64, args_ptr: usize) -> Option<u64> {
    let a = |i: usize| read_arg(args_ptr, i);
    match op {
        x if x == RtOp::BytesPush as u64 => {
            if crate::rt::plugin_sandbox::charge_memory(1) {
                with_bytes_buf_mut(a(0), |b| b.push((a(1) & 0xFF) as u8));
            }
            Some(0)
        }
        x if x == RtOp::BytesSet as u64 => {
            let (idx, val) = (a(1) as usize, (a(2) & 0xFF) as u8);
            with_bytes_buf_mut(a(0), |b| { if idx < b.len() { b[idx] = val; } });
            Some(0)
        }
        x if x == RtOp::BytesExtend as u64 => {
            let other = read_bytes_buf(a(1));
            if crate::rt::plugin_sandbox::tick_fuel(1 + other.len() as i64 / 64) == 0 { return Some(0); }
            if crate::rt::plugin_sandbox::charge_memory(other.len()) {
                with_bytes_buf_mut(a(0), |b| b.extend_from_slice(&other));
            }
            Some(0)
        }
        _ => None,
    }
}

fn bytes_str_op(op: u64, buf: &[u8]) -> Option<String> {
    if crate::rt::plugin_sandbox::tick_fuel(1 + buf.len() as i64 / 64) == 0 { return Some(String::new()); }
    match op {
        x if x == RtOp::BytesToUtf8 as u64 => Some(String::from_utf8_lossy(buf).into_owned()),
        x if x == RtOp::BytesToHex as u64 => Some(bytes_to_hex(buf)),
        x if x == RtOp::BytesBlake3 as u64 => Some(crate::blake3::hash_hex(buf)),
        _ => None,
    }
}

fn dispatch_strings(op: u64, args_ptr: usize, rets_ptr: usize) -> Option<u64> {
    let a = |i: usize| read_arg(args_ptr, i);
    let put_str = |s: String| {
        let (p, l) = alloc_rt_str(s);
        write_ret(rets_ptr, 0, p);
        write_ret(rets_ptr, 1, l);
        0
    };
    if matches!(op, x if x == RtOp::BytesToUtf8 as u64 || x == RtOp::BytesToHex as u64 || x == RtOp::BytesBlake3 as u64) {
        let fallback = if op == RtOp::BytesBlake3 as u64 { crate::blake3::hash_hex(b"") } else { String::new() };
        let s = with_bytes_buf(a(0), |b| bytes_str_op(op, b).unwrap_or_default()).unwrap_or(fallback);
        return Some(put_str(s));
    }
    match op {
        x if x == RtOp::FloatToStr as u64 => Some(put_str(f64::from_bits(a(0)).to_string())),
        x if x == RtOp::StrParseF64 as u64 => Some(slice_to_str(a(0), a(1)).trim().parse::<f64>().unwrap_or(0.0).to_bits()),
        _ => None,
    }
}

pub fn dispatch(op: u64, args_ptr: usize, rets_ptr: usize) -> u64 {
    if let Some(r) = dispatch_create(op, args_ptr) { return r; }
    if let Some(r) = dispatch_inspect(op, args_ptr) { return r; }
    if let Some(r) = dispatch_mutate(op, args_ptr) { return r; }
    if let Some(r) = dispatch_strings(op, args_ptr, rets_ptr) { return r; }
    if let Some(r) = crate::rt::compress::dispatch_compress(op, args_ptr) { return r; }
    0
}
