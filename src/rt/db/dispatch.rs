// SPDX-License-Identifier: Apache-2.0

use crate::rt::db::types::{dbs, rows_pool, DbInstance, QueryRows};
use crate::rt::ffi::{read_arg, slice_to_str, write_ret};
use crate::rt::json::{stringify_val, JsonVal};
use crate::rt::{alloc_rt_str, RtOp};

fn dispatch_kv_open_close(op: u64, args_ptr: usize) -> Option<u64> {
    if op == RtOp::DbOpen as u64 {
        let path = slice_to_str(read_arg(args_ptr, 0), read_arg(args_ptr, 1));
        let inst = DbInstance::open(path);
        let mut g = dbs().lock().unwrap_or_else(|e| e.into_inner());
        let id = g.len() as u64;
        g.push(Some(inst));
        return Some(id);
    }
    if op == RtOp::DbClose as u64 {
        let h = read_arg(args_ptr, 0) as usize;
        let mut g = dbs().lock().unwrap_or_else(|e| e.into_inner());
        if let Some(slot) = g.get_mut(h) {
            if let Some(inst) = slot.take() { inst.flush(); }
        }
        return Some(0);
    }
    None
}

fn dispatch_kv_ops(op: u64, args_ptr: usize, rets_ptr: usize) -> Option<u64> {
    if op < RtOp::DbKvSet as u64 || op > RtOp::DbKvDel as u64 {
        return None;
    }
    let h = read_arg(args_ptr, 0) as usize;
    let k = slice_to_str(read_arg(args_ptr, 1), read_arg(args_ptr, 2));
    if op == RtOp::DbKvSet as u64 {
        let val = slice_to_str(read_arg(args_ptr, 3), read_arg(args_ptr, 4)).to_string();
        let mut g = dbs().lock().unwrap_or_else(|e| e.into_inner());
        if let Some(Some(db)) = g.get_mut(h) { db.kv.insert(k.to_string(), val); db.flush(); }
        return Some(0);
    }
    if op == RtOp::DbKvGet as u64 {
        let val = dbs().lock().unwrap_or_else(|e| e.into_inner())
            .get(h).and_then(|o| o.as_ref()).and_then(|db| db.kv.get(k).cloned()).unwrap_or_default();
        let (p, l) = alloc_rt_str(val);
        write_ret(rets_ptr, 0, p);
        write_ret(rets_ptr, 1, l);
        return Some(0);
    }
    if op == RtOp::DbKvHas as u64 {
        let has = dbs().lock().unwrap_or_else(|e| e.into_inner())
            .get(h).and_then(|o| o.as_ref()).map(|db| db.kv.contains_key(k)).unwrap_or(false);
        return Some(u64::from(has));
    }
    if op == RtOp::DbKvDel as u64 {
        let mut g = dbs().lock().unwrap_or_else(|e| e.into_inner());
        let existed = if let Some(Some(db)) = g.get_mut(h) {
            let ex = db.kv.remove(k).is_some();
            if ex { db.flush(); }
            ex
        } else { false };
        return Some(u64::from(existed));
    }
    None
}

pub(crate) fn rows_to_json(qrows: &QueryRows) -> String {
    let arr = JsonVal::Array(
        qrows.rows.iter().map(|r| {
            let entries = qrows.columns.iter().enumerate().map(|(ci, cname)| {
                (cname.clone(), r[ci].to_json())
            }).collect();
            JsonVal::Object(entries)
        }).collect(),
    );
    let mut s = String::new();
    stringify_val(&arr, &mut s);
    s
}

fn dispatch_sql(op: u64, args_ptr: usize, rets_ptr: usize) -> Option<u64> {
    if op < RtOp::DbExec as u64 || op > RtOp::DbQueryJson as u64 {
        return None;
    }
    let h = read_arg(args_ptr, 0) as usize;
    let sql = slice_to_str(read_arg(args_ptr, 1), read_arg(args_ptr, 2));
    if op == RtOp::DbExec as u64 {
        let mut g = dbs().lock().unwrap_or_else(|e| e.into_inner());
        let res = if let Some(Some(db)) = g.get_mut(h) { db.exec_sql(sql) as u64 } else { 0 };
        return Some(res);
    }
    if op == RtOp::DbQuery as u64 {
        let qrows = dbs().lock().unwrap_or_else(|e| e.into_inner())
            .get(h).and_then(|o| o.as_ref()).map(|db| db.query_sql(sql))
            .unwrap_or(QueryRows { columns: Vec::new(), rows: Vec::new() });
        let mut rp = rows_pool().lock().unwrap_or_else(|e| e.into_inner());
        let rid = rp.len() as u64;
        rp.push(qrows);
        return Some(rid);
    }
    if op == RtOp::DbQueryJson as u64 {
        let qrows = dbs().lock().unwrap_or_else(|e| e.into_inner())
            .get(h).and_then(|o| o.as_ref()).map(|db| db.query_sql(sql))
            .unwrap_or(QueryRows { columns: Vec::new(), rows: Vec::new() });
        let (p, l) = alloc_rt_str(rows_to_json(&qrows));
        write_ret(rets_ptr, 0, p);
        write_ret(rets_ptr, 1, l);
        return Some(0);
    }
    None
}

fn dispatch_rows(op: u64, args_ptr: usize, rets_ptr: usize) -> Option<u64> {
    if op < RtOp::RowsLen as u64 || op > RtOp::RowsGetStr as u64 {
        return None;
    }
    let rh = read_arg(args_ptr, 0) as usize;
    if op == RtOp::RowsLen as u64 {
        let rp = rows_pool().lock().unwrap_or_else(|e| e.into_inner());
        return Some(rp.get(rh).map(|r| r.rows.len() as u64).unwrap_or(0));
    }
    let ridx = read_arg(args_ptr, 1) as usize;
    let col = slice_to_str(read_arg(args_ptr, 2), read_arg(args_ptr, 3));
    if op == RtOp::RowsGetI64 as u64 {
        let rp = rows_pool().lock().unwrap_or_else(|e| e.into_inner());
        let val = rp.get(rh).and_then(|qr| {
            let cidx = qr.columns.iter().position(|c| c == col)?;
            qr.rows.get(ridx)?.get(cidx).map(|c| c.as_i64())
        }).unwrap_or(0) as u64;
        return Some(val);
    }
    if op == RtOp::RowsGetStr as u64 {
        let s = rows_pool().lock().unwrap_or_else(|e| e.into_inner())
            .get(rh).and_then(|qr| {
                let cidx = qr.columns.iter().position(|c| c == col)?;
                qr.rows.get(ridx)?.get(cidx).map(|c| c.as_str())
            }).unwrap_or_default();
        let (p, l) = alloc_rt_str(s);
        write_ret(rets_ptr, 0, p);
        write_ret(rets_ptr, 1, l);
        return Some(0);
    }
    None
}

pub fn dispatch(op: u64, args_ptr: usize, rets_ptr: usize) -> u64 {
    if let Some(rc) = dispatch_kv_open_close(op, args_ptr) { return rc; }
    if let Some(rc) = dispatch_kv_ops(op, args_ptr, rets_ptr) { return rc; }
    if let Some(rc) = dispatch_sql(op, args_ptr, rets_ptr) { return rc; }
    if let Some(rc) = dispatch_rows(op, args_ptr, rets_ptr) { return rc; }
    if let Some(rc) = super::tx_params::dispatch_tx_params(op, args_ptr, rets_ptr) { return rc; }
    if let Some(rc) = super::pg_wire::dispatch_pg_wire(op, args_ptr, rets_ptr) { return rc; }
    if let Some(rc) = super::redis_resp::dispatch_redis(op, args_ptr, rets_ptr) { return rc; }
    if let Some(rc) = super::pool::dispatch_pool(op, args_ptr, rets_ptr) { return rc; }
    if let Some(rc) = super::pg_tx::dispatch_pg_tx(op, args_ptr, rets_ptr) { return rc; }
    0
}
