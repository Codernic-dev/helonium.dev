// SPDX-License-Identifier: Apache-2.0

pub mod deflate;
pub mod doc;
pub mod lz4;
pub mod zip;

use crate::rt::bytes_store::{alloc_bytes_buf, read_bytes_buf, with_bytes_buf};
use crate::rt::encoding::{base64_decode, base64_encode};
use crate::rt::ffi::{read_arg, slice_to_str};
use crate::rt::json::{alloc_json, value as jval, JsonVal};
use crate::rt::RtOp;

pub fn dispatch_compress(op: u64, args_ptr: usize) -> Option<u64> {
    let h = read_arg(args_ptr, 0);
    let out = match op {
        x if x == RtOp::BytesDeflate as u64 => with_bytes_buf(h, deflate::deflate_compress),
        x if x == RtOp::BytesInflate as u64 => with_bytes_buf(h, |b| deflate::deflate_decompress(b).unwrap_or_default()),
        x if x == RtOp::BytesLz4Pack as u64 => with_bytes_buf(h, lz4::lz4_compress),
        x if x == RtOp::BytesLz4Unpack as u64 => with_bytes_buf(h, |b| lz4::lz4_decompress(b).unwrap_or_default()),
        _ => return None,
    };
    Some(alloc_bytes_buf(out.unwrap_or_default()))
}

fn read_json_val(h: u64) -> JsonVal {
    let g = jval::table().lock().unwrap_or_else(|e| e.into_inner());
    g.get(h as usize).cloned().unwrap_or(JsonVal::Invalid)
}

fn json_to_zip_entries(val: &JsonVal) -> Vec<(String, Vec<u8>)> {
    let JsonVal::Object(pairs) = val else { return Vec::new(); };
    let mut out = Vec::with_capacity(pairs.len());
    for (k, v) in pairs {
        match v {
            JsonVal::Str(s) => out.push((k.clone(), s.as_bytes().to_vec())),
            JsonVal::Object(fields) => {
                if let Some((_, JsonVal::Str(b64))) = fields.iter().find(|(fk, _)| fk == "b64") {
                    out.push((k.clone(), base64_decode(b64)));
                }
            }
            _ => {}
        }
    }
    out
}

fn json_to_doc_vars(val: &JsonVal) -> Vec<(String, String)> {
    let JsonVal::Object(pairs) = val else { return Vec::new(); };
    pairs.iter().map(|(k, v)| {
        let s = match v {
            JsonVal::Str(s) => s.clone(),
            JsonVal::Int(i) => i.to_string(),
            JsonVal::Float(f) => f.to_string(),
            JsonVal::Bool(b) => b.to_string(),
            _ => String::new(),
        };
        (k.clone(), s)
    }).collect()
}

pub fn dispatch_zip_doc(op: u64, args_ptr: usize, _rets_ptr: usize) -> u64 {
    let a = |i: usize| read_arg(args_ptr, i);
    match op {
        x if x == RtOp::ZipPackJson as u64 => {
            let entries = json_to_zip_entries(&read_json_val(a(0)));
            alloc_bytes_buf(zip::zip_pack_entries(&entries))
        }
        x if x == RtOp::ZipUnpackJson as u64 => {
            let raw = read_bytes_buf(a(0));
            let pairs = zip::zip_unpack_entries(&raw).unwrap_or_default().into_iter().map(|(k, v)| {
                let jv = match String::from_utf8(v.clone()) {
                    Ok(text) => JsonVal::Str(text),
                    Err(_) => JsonVal::Object(vec![("b64".into(), JsonVal::Str(base64_encode(&v)))]),
                };
                (k, jv)
            }).collect();
            alloc_json(JsonVal::Object(pairs))
        }
        x if x == RtOp::DocDocxRender as u64 => {
            let tpl = read_bytes_buf(a(0));
            let vars = json_to_doc_vars(&read_json_val(a(1)));
            alloc_bytes_buf(doc::docx_render(&tpl, &vars).unwrap_or_default())
        }
        x if x == RtOp::DocPdfRenderText as u64 => {
            let title = slice_to_str(a(0), a(1));
            let body = slice_to_str(a(2), a(3));
            alloc_bytes_buf(doc::pdf_render_text(title, body))
        }
        _ => 0,
    }
}
