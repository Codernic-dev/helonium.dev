// SPDX-License-Identifier: Apache-2.0

use std::collections::HashMap;
use std::sync::{Mutex, OnceLock};

use crate::rt::containers::read_vec_strs;
use crate::rt::db::types::{dbs, rows_pool, QueryRows, Table};
use crate::rt::ffi::{read_arg, slice_to_str, write_ret};
use crate::rt::RtOp;

type TxState = (HashMap<String, String>, HashMap<String, Table>);
type TxSnapshots = HashMap<usize, TxState>;

static TX_SNAPSHOTS: OnceLock<Mutex<TxSnapshots>> = OnceLock::new();

fn tx_snapshots() -> &'static Mutex<TxSnapshots> {
    TX_SNAPSHOTS.get_or_init(|| Mutex::new(HashMap::with_capacity(8)))
}

fn format_sql_literal(p: &str) -> String {
    if p == super::pg_tx::PG_NULL_SENTINEL {
        return "NULL".to_string();
    }
    let is_int = !p.is_empty()
        && (p.bytes().all(|b| b.is_ascii_digit())
            || (p.starts_with('-') && p.len() > 1 && p[1..].bytes().all(|b| b.is_ascii_digit())));
    if is_int { p.to_string() } else { format!("'{}'", p.replace('\'', "''")) }
}

pub fn bind_sql_params(sql: &str, params: &[String]) -> String {
    let mut out = String::with_capacity(sql.len() + 32);
    let chars: Vec<char> = sql.chars().collect();
    let (mut i, mut in_quote, mut q_idx) = (0, false, 0);
    while i < chars.len() {
        let c = chars[i];
        if c == '\'' {
            out.push('\'');
            i += 1;
            if in_quote && i < chars.len() && chars[i] == '\'' { out.push('\''); i += 1; }
            else { in_quote = !in_quote; }
        } else if !in_quote && c == '?' {
            let s = params.get(q_idx).map(|p| format_sql_literal(p)).unwrap_or_else(|| "?".to_string());
            out.push_str(&s);
            q_idx += 1;
            i += 1;
        } else if !in_quote && c == '$' && i + 1 < chars.len() && chars[i + 1].is_ascii_digit() {
            i += 1;
            let mut num_str = String::new();
            while i < chars.len() && chars[i].is_ascii_digit() { num_str.push(chars[i]); i += 1; }
            if let Ok(idx) = num_str.parse::<usize>() {
                if idx > 0 && idx <= params.len() { out.push_str(&format_sql_literal(&params[idx - 1])); }
                else { out.push('$'); out.push_str(&num_str); }
            }
        } else { out.push(c); i += 1; }
    }
    out
}

fn handle_tx_control(op: u64, h: usize, rets_ptr: usize) -> Option<u64> {
    if op == RtOp::DbBegin as u64 {
        let g = dbs().lock().unwrap_or_else(|e| e.into_inner());
        if let Some(Some(db)) = g.get(h) {
            tx_snapshots().lock().unwrap_or_else(|e| e.into_inner())
                .insert(h, (db.kv.clone(), db.tables.clone()));
        }
        write_ret(rets_ptr, 0, 1);
        return Some(1);
    }
    if op == RtOp::DbCommit as u64 {
        tx_snapshots().lock().unwrap_or_else(|e| e.into_inner()).remove(&h);
        let mut g = dbs().lock().unwrap_or_else(|e| e.into_inner());
        if let Some(Some(db)) = g.get_mut(h) { db.flush(); }
        write_ret(rets_ptr, 0, 1);
        return Some(1);
    }
    if op == RtOp::DbRollback as u64 {
        let saved = tx_snapshots().lock().unwrap_or_else(|e| e.into_inner()).remove(&h);
        if let Some((kv, tables)) = saved {
            let mut g = dbs().lock().unwrap_or_else(|e| e.into_inner());
            if let Some(Some(db)) = g.get_mut(h) { db.kv = kv; db.tables = tables; db.flush(); }
            write_ret(rets_ptr, 0, 1);
            return Some(1);
        }
        write_ret(rets_ptr, 0, 0);
        return Some(0);
    }
    None
}

fn handle_exec_params(h: usize, sql: &str, params_h: u64, rets_ptr: usize) -> u64 {
    let bound = bind_sql_params(sql, &read_vec_strs(params_h));
    let mut g = dbs().lock().unwrap_or_else(|e| e.into_inner());
    let rc = if let Some(Some(db)) = g.get_mut(h) {
        let affected = db.exec_sql(&bound);
        db.flush();
        affected as u64
    } else { 0 };
    write_ret(rets_ptr, 0, rc);
    rc
}

fn handle_query_params(h: usize, sql: &str, params_h: u64, rets_ptr: usize) -> u64 {
    let bound = bind_sql_params(sql, &read_vec_strs(params_h));
    let qrows = dbs().lock().unwrap_or_else(|e| e.into_inner())
        .get(h).and_then(|o| o.as_ref()).map(|db| db.query_sql(&bound))
        .unwrap_or(QueryRows { columns: Vec::new(), rows: Vec::new() });
    let mut rp = rows_pool().lock().unwrap_or_else(|e| e.into_inner());
    let rid = rp.len() as u64;
    rp.push(qrows);
    write_ret(rets_ptr, 0, rid);
    rid
}

pub fn dispatch_tx_params(op: u64, args_ptr: usize, rets_ptr: usize) -> Option<u64> {
    if op < RtOp::DbBegin as u64 || op > RtOp::DbQueryParams as u64 { return None; }
    let h = read_arg(args_ptr, 0) as usize;
    if let Some(rc) = handle_tx_control(op, h, rets_ptr) { return Some(rc); }
    let sql = slice_to_str(read_arg(args_ptr, 1), read_arg(args_ptr, 2));
    let params_h = read_arg(args_ptr, 3);
    if op == RtOp::DbExecParams as u64 {
        return Some(handle_exec_params(h, sql, params_h, rets_ptr));
    }
    if op == RtOp::DbQueryParams as u64 {
        return Some(handle_query_params(h, sql, params_h, rets_ptr));
    }
    None
}
