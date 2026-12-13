// SPDX-License-Identifier: Apache-2.0

use crate::rt::bytes_store::{alloc_bytes_buf, read_bytes_buf};
use crate::rt::ffi::{read_arg, slice_to_str, write_ret};
use crate::rt::json::{alloc_json, stringify_val, JsonVal};
use crate::rt::RtOp;

use super::parser::write_req_response;
use super::resp_fmt::{parse_headers_json, sanitize_hdr};
use super::server::{mutate_req_slot, read_req_slot, take_req_slot};

fn map_to_json_handle<'a, I: Iterator<Item = (&'a String, &'a String)>>(it: I) -> u64 {
    let pairs: Vec<(String, JsonVal)> = it.map(|(k, v)| (k.clone(), JsonVal::Str(v.clone()))).collect();
    let mut s = String::new();
    stringify_val(&JsonVal::Object(pairs), &mut s);
    crate::rt::json::parse_json_str(&s).map(alloc_json).unwrap_or(0)
}

fn dispatch_req_set_hdr(args_ptr: usize) -> u64 {
    let rh = read_arg(args_ptr, 0) as usize;
    let k = sanitize_hdr(slice_to_str(read_arg(args_ptr, 1), read_arg(args_ptr, 2)));
    let v = sanitize_hdr(slice_to_str(read_arg(args_ptr, 3), read_arg(args_ptr, 4)));
    mutate_req_slot(rh, |r| r.resp_headers.push((k, v)));
    0
}

fn dispatch_req_respond_hdrs(args_ptr: usize, is_bytes: bool) -> u64 {
    let rh = read_arg(args_ptr, 0) as usize;
    let status = read_arg(args_ptr, 1) as u16;
    let ctype = slice_to_str(read_arg(args_ptr, 2), read_arg(args_ptr, 3)).to_owned();
    let hdr_json = slice_to_str(read_arg(args_ptr, 4), read_arg(args_ptr, 5)).to_owned();
    let body = if is_bytes {
        read_bytes_buf(read_arg(args_ptr, 6))
    } else {
        slice_to_str(read_arg(args_ptr, 6), read_arg(args_ptr, 7)).as_bytes().to_vec()
    };
    if let Some(mut req) = take_req_slot(rh) {
        req.resp_headers.extend(parse_headers_json(&hdr_json));
        write_req_response(&mut req, status, &ctype, &body);
    }
    0
}

pub(super) fn dispatch_req_ext(op: u64, args_ptr: usize, _rets_ptr: usize) -> Option<u64> {
    let rh = read_arg(args_ptr, 0) as usize;
    match op {
        x if x == RtOp::HttpReqBodyBytes as u64 => {
            let bytes = read_req_slot(rh, |r| r.body_bytes.clone()).unwrap_or_default();
            Some(alloc_bytes_buf(bytes))
        }
        x if x == RtOp::HttpReqHeadersJson as u64 => {
            Some(read_req_slot(rh, |r| map_to_json_handle(r.headers.iter())).unwrap_or(0))
        }
        x if x == RtOp::HttpReqQueryJson as u64 => {
            Some(read_req_slot(rh, |r| map_to_json_handle(r.query.iter())).unwrap_or(0))
        }
        x if x == RtOp::HttpReqSetHeader as u64 => Some(dispatch_req_set_hdr(args_ptr)),
        x if x == RtOp::HttpReqRespondHeaders as u64 => Some(dispatch_req_respond_hdrs(args_ptr, false)),
        x if x == RtOp::HttpReqRespondBytesHeaders as u64 => Some(dispatch_req_respond_hdrs(args_ptr, true)),
        _ => None,
    }
}

pub(super) fn dispatch_resp_ext(op: u64, args_ptr: usize, rets_ptr: usize) -> Option<u64> {
    let body_ptr = read_arg(args_ptr, 0);
    match op {
        x if x == RtOp::HttpRespHeader as u64 => {
            let name = slice_to_str(read_arg(args_ptr, 2), read_arg(args_ptr, 3)).to_ascii_lowercase();
            let val = super::request_full::get_resp_header(body_ptr, &name).unwrap_or_default();
            let (p, l) = crate::rt::alloc_rt_str(val);
            write_ret(rets_ptr, 0, p);
            write_ret(rets_ptr, 1, l);
            Some(0)
        }
        x if x == RtOp::HttpRespHeadersJson as u64 => {
            let hdrs = super::request_full::get_resp_headers_all(body_ptr);
            Some(map_to_json_handle(hdrs.iter()))
        }
        x if x == RtOp::HttpRespBodyBytes as u64 => {
            let raw = super::request_full::get_resp_body_bytes(body_ptr)
                .unwrap_or_else(|| slice_to_str(body_ptr, read_arg(args_ptr, 1)).as_bytes().to_vec());
            Some(alloc_bytes_buf(raw))
        }
        _ => None,
    }
}
