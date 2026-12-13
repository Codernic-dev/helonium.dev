// SPDX-License-Identifier: Apache-2.0

pub mod async_slab;
pub mod map_slab;
pub mod set_slab;
pub mod staging;
pub mod vec_slab;

pub fn dispatch_free(op: u64, args_ptr: usize) -> u64 {
    let h = read_arg(args_ptr, 0);
    if op == RtOp::VecMultiFree as u64 { vec_slab::vec_multi_free(h); }
    else if op == RtOp::MapFree as u64 { map_slab::map_free(h); }
    else if op == RtOp::SetFree as u64 { set_slab::set_free(h); }
    else if op == RtOp::BytesFree as u64 { crate::rt::bytes_store::free_bytes_buf(h); }
    0
}

pub fn reset_all_slabs() {
    vec_slab::reset_vec_slab();
    map_slab::reset_map_slab();
    set_slab::reset_set_slab();
}

pub use vec_slab::read_vec_strs;

use crate::rt::bytes_store::read_bytes_buf;
use crate::rt::ffi::{read_arg, slice_to_str};
use crate::rt::store::{create_scalar_vec, create_str_vec};
use crate::rt::RtOp;
use map_slab::MapKey;

fn extract_key(kind: u64, args_ptr: usize, off: usize) -> MapKey {
    match kind {
        0 => MapKey::I64(read_arg(args_ptr, off) as i64),
        1 => MapKey::Bool(read_arg(args_ptr, off) != 0),
        2 => MapKey::Str(slice_to_str(read_arg(args_ptr, off), read_arg(args_ptr, off + 1)).to_string()),
        _ => MapKey::Bytes(read_bytes_buf(read_arg(args_ptr, off))),
    }
}

fn dispatch_vec_ops(op: u64, args_ptr: usize) -> Option<u64> {
    if op == RtOp::VecMultiNew as u64 {
        return Some(vec_slab::vec_multi_new(read_arg(args_ptr, 0) as usize));
    }
    if op == RtOp::VecMultiPush as u64 {
        vec_slab::vec_multi_push(read_arg(args_ptr, 0), staging::stage_take());
        return Some(0);
    }
    if op == RtOp::VecMultiLen as u64 {
        return Some(vec_slab::vec_any_len(read_arg(args_ptr, 0)) as u64);
    }
    if op == RtOp::VecMultiIsEmpty as u64 {
        return Some(u64::from(vec_slab::vec_any_len(read_arg(args_ptr, 0)) == 0));
    }
    if op == RtOp::VecMultiGet as u64 {
        let opt = vec_slab::vec_multi_get(read_arg(args_ptr, 0), read_arg(args_ptr, 1) as usize);
        return Some(handle_slot_option(opt));
    }
    if op == RtOp::VecMultiSet as u64 {
        let ok = vec_slab::vec_multi_set(read_arg(args_ptr, 0), read_arg(args_ptr, 1) as usize, staging::stage_take());
        return Some(u64::from(ok));
    }
    if op == RtOp::VecMultiRemove as u64 {
        let opt = vec_slab::vec_multi_remove(read_arg(args_ptr, 0), read_arg(args_ptr, 1) as usize);
        return Some(handle_slot_option(opt));
    }
    if op == RtOp::VecMultiPopOpt as u64 {
        let opt = vec_slab::vec_multi_pop_opt(read_arg(args_ptr, 0));
        return Some(handle_slot_option(opt));
    }
    if op == RtOp::VecMultiClear as u64 {
        vec_slab::vec_multi_clear(read_arg(args_ptr, 0));
        return Some(0);
    }
    None
}

fn handle_slot_option(opt: Option<Vec<u64>>) -> u64 {
    if let Some(slots) = opt {
        staging::stage_set(&slots);
        1
    } else {
        staging::stage_clear();
        0
    }
}

fn dispatch_map_ops(op: u64, args_ptr: usize) -> Option<u64> {
    let h = read_arg(args_ptr, 0);
    if op == RtOp::MapNew as u64 { return Some(map_slab::map_new()); }
    if op == RtOp::MapInsert as u64 {
        let k = extract_key(read_arg(args_ptr, 1), args_ptr, 2);
        map_slab::map_insert(h, k, staging::stage_take());
        return Some(0);
    }
    if op == RtOp::MapGet as u64 {
        let k = extract_key(read_arg(args_ptr, 1), args_ptr, 2);
        return Some(handle_slot_option(map_slab::map_get(h, &k)));
    }
    if op == RtOp::MapRemove as u64 {
        let k = extract_key(read_arg(args_ptr, 1), args_ptr, 2);
        return Some(handle_slot_option(map_slab::map_remove(h, &k)));
    }
    if op == RtOp::MapContainsKey as u64 {
        let k = extract_key(read_arg(args_ptr, 1), args_ptr, 2);
        return Some(u64::from(map_slab::map_contains_key(h, &k)));
    }
    if op == RtOp::MapLen as u64 { return Some(map_slab::map_len(h) as u64); }
    if op == RtOp::MapIsEmpty as u64 { return Some(u64::from(map_slab::map_len(h) == 0)); }
    if op == RtOp::MapKeys as u64 { return Some(collect_map_keys(h)); }
    None
}

fn collect_map_keys(h: u64) -> u64 {
    let keys = map_slab::map_keys(h);
    if keys.is_empty() { return create_scalar_vec(Vec::new()); }
    match &keys[0] {
        MapKey::Str(_) => {
            let str_keys: Vec<String> = keys.into_iter().filter_map(|k| match k { MapKey::Str(s) => Some(s), _ => None }).collect();
            create_str_vec(str_keys)
        }
        _ => {
            let scalar_keys: Vec<i64> = keys.into_iter().filter_map(|k| match k { MapKey::I64(v) => Some(v), MapKey::Bool(b) => Some(if b { 1 } else { 0 }), _ => None }).collect();
            create_scalar_vec(scalar_keys)
        }
    }
}

fn dispatch_set_ops(op: u64, args_ptr: usize) -> Option<u64> {
    let h = read_arg(args_ptr, 0);
    if op == RtOp::SetNew as u64 { return Some(set_slab::set_new()); }
    if op == RtOp::SetLen as u64 { return Some(set_slab::set_len(h) as u64); }
    if op == RtOp::SetIsEmpty as u64 { return Some(u64::from(set_slab::set_len(h) == 0)); }
    if op == RtOp::SetInsert as u64 {
        let k = extract_key(read_arg(args_ptr, 1), args_ptr, 2);
        return Some(u64::from(set_slab::set_insert(h, k)));
    }
    if op == RtOp::SetContains as u64 {
        let k = extract_key(read_arg(args_ptr, 1), args_ptr, 2);
        return Some(u64::from(set_slab::set_contains(h, &k)));
    }
    if op == RtOp::SetRemove as u64 {
        let k = extract_key(read_arg(args_ptr, 1), args_ptr, 2);
        return Some(u64::from(set_slab::set_remove(h, &k)));
    }
    None
}

pub fn dispatch(op: u64, args_ptr: usize, _rets_ptr: usize) -> u64 {
    if op == RtOp::StageClear as u64 { staging::stage_clear(); return 0; }
    if op == RtOp::StagePushSlot as u64 { staging::stage_push(read_arg(args_ptr, 0)); return 0; }
    if op == RtOp::StageReadSlot as u64 { return staging::stage_read(read_arg(args_ptr, 0) as usize); }
    if op == RtOp::StageLen as u64 { return staging::stage_len() as u64; }
    if let Some(res) = dispatch_vec_ops(op, args_ptr) { return res; }
    if let Some(res) = dispatch_map_ops(op, args_ptr) { return res; }
    if let Some(res) = dispatch_set_ops(op, args_ptr) { return res; }
    if op == RtOp::ChanMultiSend as u64 {
        let _ = crate::rt::async_rt::channel::send_slots(read_arg(args_ptr, 0) as usize, staging::stage_take(), true);
        return 0;
    }
    if op == RtOp::ChanMultiRecv as u64 {
        let slots = crate::rt::async_rt::channel::recv_slots(read_arg(args_ptr, 0) as usize).unwrap_or_default();
        staging::stage_set(&slots);
        return slots.first().copied().unwrap_or(0);
    }
    if op == RtOp::AsyncMultiAwait as u64 {
        let slots = crate::rt::async_rt::task::await_multi(read_arg(args_ptr, 0) as usize);
        staging::stage_set(&slots);
        if !slots.is_empty() { crate::rt::ffi::write_ret(_rets_ptr, 0, slots[0]); }
        if slots.len() >= 2 { crate::rt::ffi::write_ret(_rets_ptr, 1, slots[1]); }
        return slots.first().copied().unwrap_or(0);
    }
    0
}
