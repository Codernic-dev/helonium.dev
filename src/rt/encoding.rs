// SPDX-License-Identifier: Apache-2.0

use crate::rt::bytes_store::{alloc_bytes_buf, with_bytes_buf};
use crate::rt::ffi::{read_arg, slice_to_str, write_ret};
use crate::rt::store::alloc_rt_str;
use crate::rt::RtOp;

const B64_CHARS: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";

pub fn base64_encode(bytes: &[u8]) -> String {
    let mut out = String::with_capacity(bytes.len().div_ceil(3) * 4);
    for chunk in bytes.chunks(3) {
        let b0 = chunk[0];
        let b1 = chunk.get(1).copied().unwrap_or(0);
        let b2 = chunk.get(2).copied().unwrap_or(0);
        out.push(B64_CHARS[(b0 >> 2) as usize] as char);
        out.push(B64_CHARS[(((b0 & 3) << 4) | (b1 >> 4)) as usize] as char);
        if chunk.len() > 1 {
            out.push(B64_CHARS[(((b1 & 0x0F) << 2) | (b2 >> 6)) as usize] as char);
        } else { out.push('='); }
        if chunk.len() > 2 {
            out.push(B64_CHARS[(b2 & 0x3F) as usize] as char);
        } else { out.push('='); }
    }
    out
}

fn b64_val(c: u8) -> Option<u8> {
    match c {
        b'A'..=b'Z' => Some(c - b'A'),
        b'a'..=b'z' => Some(c - b'a' + 26),
        b'0'..=b'9' => Some(c - b'0' + 52),
        b'+' => Some(62),
        b'/' => Some(63),
        _ => None,
    }
}

pub fn base64_decode(s: &str) -> Vec<u8> {
    let raw: Vec<u8> = s.bytes().filter(|b| !b.is_ascii_whitespace()).collect();
    let mut out = Vec::with_capacity(raw.len() * 3 / 4);
    for chunk in raw.chunks(4) {
        let v0 = chunk.first().copied().and_then(b64_val).unwrap_or(0);
        let v1 = chunk.get(1).copied().and_then(b64_val).unwrap_or(0);
        let v2 = chunk.get(2).copied().and_then(b64_val);
        let v3 = chunk.get(3).copied().and_then(b64_val);
        out.push((v0 << 2) | (v1 >> 4));
        if let Some(c2) = v2 {
            if chunk.get(2) != Some(&b'=') { out.push(((v1 & 0x0F) << 4) | (c2 >> 2)); }
        }
        if let Some(c3) = v3 {
            if chunk.get(3) != Some(&b'=') {
                let c2 = v2.unwrap_or(0);
                out.push(((c2 & 3) << 6) | c3);
            }
        }
    }
    out
}

pub fn url_encode(s: &str) -> String {
    let mut out = String::with_capacity(s.len() * 2);
    for &b in s.as_bytes() {
        match b {
            b'a'..=b'z' | b'A'..=b'Z' | b'0'..=b'9' | b'-' | b'_' | b'.' | b'~' => {
                out.push(b as char);
            }
            _ => {
                use std::fmt::Write;
                let _ = write!(out, "%{:02X}", b);
            }
        }
    }
    out
}

pub fn url_decode(s: &str) -> String {
    let mut bytes = Vec::with_capacity(s.len());
    let mut it = s.bytes();
    while let Some(b) = it.next() {
        if b == b'%' {
            let hi = it.next().and_then(|c| (c as char).to_digit(16));
            let lo = it.next().and_then(|c| (c as char).to_digit(16));
            if let (Some(h), Some(l)) = (hi, lo) {
                bytes.push(((h << 4) | l) as u8);
            }
        } else if b == b'+' {
            bytes.push(b' ');
        } else {
            bytes.push(b);
        }
    }
    String::from_utf8_lossy(&bytes).into_owned()
}

fn put_str_ret(rets_ptr: usize, s: String) -> u64 {
    let (p, l) = alloc_rt_str(s);
    write_ret(rets_ptr, 0, p);
    write_ret(rets_ptr, 1, l);
    0
}

pub fn dispatch(op: u64, args_ptr: usize, rets_ptr: usize) -> u64 {
    let a = |i: usize| read_arg(args_ptr, i);
    match op {
        x if x == RtOp::Base64Encode as u64 => {
            let s = with_bytes_buf(a(0), base64_encode).unwrap_or_default();
            put_str_ret(rets_ptr, s)
        }
        x if x == RtOp::Base64Decode as u64 => {
            let b = base64_decode(slice_to_str(a(0), a(1)));
            alloc_bytes_buf(b)
        }
        x if x == RtOp::HexEncode as u64 => {
            let s = with_bytes_buf(a(0), crate::rt::bytes_rt::bytes_to_hex).unwrap_or_default();
            put_str_ret(rets_ptr, s)
        }
        x if x == RtOp::HexDecode as u64 => {
            let b = crate::rt::bytes_rt::parse_hex_bytes(slice_to_str(a(0), a(1)));
            alloc_bytes_buf(b)
        }
        x if x == RtOp::UrlEncode as u64 => {
            put_str_ret(rets_ptr, url_encode(slice_to_str(a(0), a(1))))
        }
        x if x == RtOp::UrlDecode as u64 => {
            put_str_ret(rets_ptr, url_decode(slice_to_str(a(0), a(1))))
        }
        _ => 0,
    }
}
