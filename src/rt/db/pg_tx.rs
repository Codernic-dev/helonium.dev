// SPDX-License-Identifier: Apache-2.0

use std::collections::HashMap;
use std::sync::{Arc, Mutex, OnceLock};

use super::pg_tcp::PgTcpConn;
use super::pool::{checkout_pool_backend, return_pool_conn, PgPool, PoolBackend};
use super::tx_params::bind_sql_params;
use super::types::QueryRows;
use crate::rt::bytes_rt::{bytes_to_hex, parse_hex_bytes};
use crate::rt::bytes_store::{alloc_bytes_buf, with_bytes_buf};
use crate::rt::containers::read_vec_strs;
use crate::rt::ffi::{call_task_trampoline, read_arg, slice_to_str, write_ret};
use crate::rt::json::{alloc_json, parse_json_str};
use crate::rt::{alloc_rt_str, RtOp};

pub const PG_NULL_SENTINEL: &str = "\0__HELO_PG_NULL__";

enum TxBackend {
    Tcp { pool: Arc<PgPool>, conn: PgTcpConn },
    Local { pool: Arc<PgPool>, kv: HashMap<String, String>, tables: HashMap<String, super::types::Table>, rls: (String, String) },
}

static PG_TXS: OnceLock<Mutex<Vec<Option<TxBackend>>>> = OnceLock::new();

fn pg_txs() -> &'static Mutex<Vec<Option<TxBackend>>> {
    PG_TXS.get_or_init(|| Mutex::new(vec![None]))
}

fn alloc_tx(tx: TxBackend) -> i64 {
    let mut g = pg_txs().lock().unwrap_or_else(|e| e.into_inner());
    if let Some(pos) = g.iter().position(|s| s.is_none()).filter(|&p| p > 0) {
        g[pos] = Some(tx);
        return pos as i64;
    }
    let id = g.len() as i64;
    g.push(Some(tx));
    id
}

pub fn pg_tx_begin(pool_id: usize) -> i64 {
    let Some((pool, backend)) = checkout_pool_backend(pool_id) else { return -1; };
    match backend {
        PoolBackend::Tcp(mut conn) => {
            if conn.exec_extended("BEGIN", &[]).is_err() {
                return -1;
            }
            alloc_tx(TxBackend::Tcp { pool, conn })
        }
        PoolBackend::Local(kv, tables) => {
            alloc_tx(TxBackend::Local { pool, kv, tables, rls: (String::new(), String::new()) })
        }
    }
}

pub fn pg_tx_begin_rls(pool_id: usize, tenant_id: &str, actor_id: &str) -> i64 {
    let tx_id = pg_tx_begin(pool_id);
    if tx_id <= 0 { return -1; }
    let t_p = [tenant_id.to_string()];
    let a_p = [actor_id.to_string()];
    let mut g = pg_txs().lock().unwrap_or_else(|e| e.into_inner());
    let ok = match g.get_mut(tx_id as usize).and_then(Option::as_mut) {
        Some(TxBackend::Tcp { conn, .. }) => {
            conn.exec_extended("SELECT set_config('app.current_tenant_id', $1, true)", &t_p).is_ok()
                && conn.exec_extended("SELECT set_config('app.current_actor_id', $1, true)", &a_p).is_ok()
        }
        Some(TxBackend::Local { rls, .. }) => {
            *rls = (tenant_id.to_string(), actor_id.to_string());
            true
        }
        None => false,
    };
    drop(g);
    if !ok {
        let _ = pg_tx_rollback(tx_id as usize);
        return -1;
    }
    tx_id
}

pub fn pg_tx_exec(tx_id: usize, sql: &str, params: &[String]) -> i64 {
    let mut g = pg_txs().lock().unwrap_or_else(|e| e.into_inner());
    match g.get_mut(tx_id).and_then(Option::as_mut) {
        Some(TxBackend::Tcp { conn, .. }) => conn.exec_extended(sql, params).map(|(a, _)| a.max(0)).unwrap_or(-1),
        Some(TxBackend::Local { tables, kv, .. }) => {
            let mut tmp = super::types::DbInstance { path: None, kv: std::mem::take(kv), tables: std::mem::take(tables) };
            let aff = tmp.exec_sql(&bind_sql_params(sql, params));
            *kv = tmp.kv;
            *tables = tmp.tables;
            aff
        }
        None => -1,
    }
}

pub fn pg_tx_query_json(tx_id: usize, sql: &str, params: &[String]) -> String {
    let mut g = pg_txs().lock().unwrap_or_else(|e| e.into_inner());
    let qrows = match g.get_mut(tx_id).and_then(Option::as_mut) {
        Some(TxBackend::Tcp { conn, .. }) => conn.exec_extended(sql, params).map(|(_, r)| r)
            .unwrap_or(QueryRows { columns: Vec::new(), rows: Vec::new() }),
        Some(TxBackend::Local { tables, kv, .. }) => {
            let tmp = super::types::DbInstance { path: None, kv: kv.clone(), tables: tables.clone() };
            tmp.query_sql(&bind_sql_params(sql, params))
        }
        None => QueryRows { columns: Vec::new(), rows: Vec::new() },
    };
    super::dispatch::rows_to_json(&qrows)
}

pub fn pg_tx_commit(tx_id: usize) -> bool {
    let slot = pg_txs().lock().unwrap_or_else(|e| e.into_inner()).get_mut(tx_id).and_then(Option::take);
    match slot {
        Some(TxBackend::Tcp { pool, mut conn }) => {
            let ok = conn.exec_extended("COMMIT", &[]).is_ok();
            if ok { return_pool_conn(&pool, conn); }
            ok
        }
        Some(TxBackend::Local { pool, kv, tables, .. }) => {
            super::pool::commit_local_pool(&pool, kv, tables);
            true
        }
        None => false,
    }
}

pub fn pg_tx_rollback(tx_id: usize) -> bool {
    let slot = pg_txs().lock().unwrap_or_else(|e| e.into_inner()).get_mut(tx_id).and_then(Option::take);
    match slot {
        Some(TxBackend::Tcp { pool, mut conn }) => {
            let ok = conn.exec_extended("ROLLBACK", &[]).is_ok();
            if ok { return_pool_conn(&pool, conn); }
            ok
        }
        Some(TxBackend::Local { .. }) => true,
        None => false,
    }
}

fn dispatch_with_rls_tx(args_ptr: usize) -> u64 {
    let pool_id = read_arg(args_ptr, 0) as usize;
    let tenant = slice_to_str(read_arg(args_ptr, 1), read_arg(args_ptr, 2)).to_owned();
    let actor = slice_to_str(read_arg(args_ptr, 3), read_arg(args_ptr, 4)).to_owned();
    let (tramp, fn_addr, env_ptr) = (read_arg(args_ptr, 5) as usize, read_arg(args_ptr, 6) as usize, read_arg(args_ptr, 7));
    let tx_id = pg_tx_begin_rls(pool_id, &tenant, &actor);
    if tx_id <= 0 { return (-1i64) as u64; }
    let (mut pair_out, mut ir_args) = ([0u64; 4], [0u64; 16]);
    ir_args[0] = env_ptr;
    ir_args[1] = tx_id as u64;
    let rc = call_task_trampoline(tramp, fn_addr, &ir_args, &mut pair_out) as i64;
    if rc >= 0 {
        if pg_tx_commit(tx_id as usize) { rc as u64 } else { let _ = pg_tx_rollback(tx_id as usize); (-1i64) as u64 }
    } else {
        let _ = pg_tx_rollback(tx_id as usize);
        rc as u64
    }
}

pub(super) fn dispatch_pg_tx(op: u64, args_ptr: usize, rets_ptr: usize) -> Option<u64> {
    let a = |i: usize| read_arg(args_ptr, i);
    let rc = match op {
        x if x == RtOp::PgTxBegin as u64 => pg_tx_begin(a(0) as usize) as u64,
        x if x == RtOp::PgTxBeginRls as u64 => pg_tx_begin_rls(a(0) as usize, slice_to_str(a(1), a(2)), slice_to_str(a(3), a(4))) as u64,
        x if x == RtOp::PgTxExec as u64 => pg_tx_exec(a(0) as usize, slice_to_str(a(1), a(2)), &read_vec_strs(a(3))) as u64,
        x if x == RtOp::PgTxQueryJson as u64 => {
            let j = pg_tx_query_json(a(0) as usize, slice_to_str(a(1), a(2)), &read_vec_strs(a(3)));
            parse_json_str(&j).map(alloc_json).unwrap_or(0)
        }
        x if x == RtOp::PgTxCommit as u64 => u64::from(pg_tx_commit(a(0) as usize)),
        x if x == RtOp::PgTxRollback as u64 => u64::from(pg_tx_rollback(a(0) as usize)),
        x if x == RtOp::PgBytesParam as u64 => {
            let hex = with_bytes_buf(a(0), |b| format!("\\x{}", bytes_to_hex(b))).unwrap_or_else(|| "\\x".into());
            let (p, l) = alloc_rt_str(hex);
            write_ret(rets_ptr, 0, p); write_ret(rets_ptr, 1, l); return Some(0);
        }
        x if x == RtOp::PgDecodeBytea as u64 => {
            let s = slice_to_str(a(0), a(1));
            let clean = s.strip_prefix("\\x").or_else(|| s.strip_prefix("\\X")).unwrap_or(s);
            return Some(alloc_bytes_buf(parse_hex_bytes(clean)));
        }
        x if x == RtOp::PgNullParam as u64 => {
            let (p, l) = alloc_rt_str(PG_NULL_SENTINEL.to_string());
            write_ret(rets_ptr, 0, p); write_ret(rets_ptr, 1, l); return Some(0);
        }
        x if x == RtOp::PgWithRlsTx as u64 => dispatch_with_rls_tx(args_ptr),
        _ => return None,
    };
    write_ret(rets_ptr, 0, rc);
    Some(rc)
}
