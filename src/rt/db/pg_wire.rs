// SPDX-License-Identifier: Apache-2.0

use std::sync::{Mutex, OnceLock};

use super::pg_tcp::PgTcpConn;
use crate::rt::bytes_store::alloc_bytes;
use crate::rt::containers::read_vec_strs;
use crate::rt::db::tx_params::bind_sql_params;
use crate::rt::db::types::{DbInstance, QueryRows};
use crate::rt::ffi::{read_arg, slice_to_str, write_ret};
use crate::rt::json::{alloc_json, parse_json_str};
use crate::rt::RtOp;

enum PgBackend {
    Local(DbInstance),
    Tcp(PgTcpConn),
}

static PG_POOL: OnceLock<Mutex<Vec<PgBackend>>> = OnceLock::new();

fn pg_pool() -> &'static Mutex<Vec<PgBackend>> {
    PG_POOL.get_or_init(|| Mutex::new(Vec::with_capacity(8)))
}

pub fn pg_encode_startup(user: &str, database: &str) -> Vec<u8> {
    let mut body = Vec::with_capacity(32 + user.len() + database.len());
    body.extend_from_slice(&[0x00, 0x03, 0x00, 0x00]);
    body.extend_from_slice(b"user\0");
    body.extend_from_slice(user.as_bytes());
    body.push(0);
    body.extend_from_slice(b"database\0");
    body.extend_from_slice(database.as_bytes());
    body.push(0);
    body.push(0);

    let total_len = (4 + body.len()) as u32;
    let mut packet = Vec::with_capacity(4 + body.len());
    packet.extend_from_slice(&total_len.to_be_bytes());
    packet.extend_from_slice(&body);
    packet
}

pub fn pg_encode_query(sql: &str, params: &[String]) -> Vec<u8> {
    let bound = bind_sql_params(sql, params);
    let total_len = (bound.len() + 5) as u32;
    let mut packet = Vec::with_capacity(1 + 4 + bound.len() + 1);
    packet.push(b'Q');
    packet.extend_from_slice(&total_len.to_be_bytes());
    packet.extend_from_slice(bound.as_bytes());
    packet.push(0);
    packet
}

fn handle_pg_connect(url: &str, rets_ptr: usize) -> u64 {
    let backend = if url == "pg://memory" || url == "postgres://memory" {
        PgBackend::Local(DbInstance::open(":memory:"))
    } else if let Some(path) = url.strip_prefix("pg://file:") {
        PgBackend::Local(DbInstance::open(path))
    } else {
        let Ok(conn) = PgTcpConn::connect(url) else {
            write_ret(rets_ptr, 0, u64::MAX);
            return u64::MAX;
        };
        PgBackend::Tcp(conn)
    };
    let mut g = pg_pool().lock().unwrap_or_else(|e| e.into_inner());
    let id = g.len() as u64;
    g.push(backend);
    write_ret(rets_ptr, 0, id);
    id
}

fn handle_pg_exec(h: usize, sql: &str, params_h: u64, rets_ptr: usize) -> u64 {
    let params = read_vec_strs(params_h);
    let mut g = pg_pool().lock().unwrap_or_else(|e| e.into_inner());
    let rc = match g.get_mut(h) {
        Some(PgBackend::Local(db)) => {
            let bound = bind_sql_params(sql, &params);
            let aff = db.exec_sql(&bound);
            db.flush();
            aff as u64
        }
        Some(PgBackend::Tcp(conn)) => conn.exec_extended(sql, &params).map(|(a, _)| a.max(0) as u64).unwrap_or(0),
        None => 0,
    };
    write_ret(rets_ptr, 0, rc);
    rc
}

fn handle_pg_query_json(h: usize, sql: &str, params_h: u64, rets_ptr: usize) -> u64 {
    let params = read_vec_strs(params_h);
    let mut g = pg_pool().lock().unwrap_or_else(|e| e.into_inner());
    let qrows = match g.get_mut(h) {
        Some(PgBackend::Local(db)) => db.query_sql(&bind_sql_params(sql, &params)),
        Some(PgBackend::Tcp(conn)) => conn.exec_extended(sql, &params).map(|(_, r)| r)
            .unwrap_or(QueryRows { columns: Vec::new(), rows: Vec::new() }),
        None => QueryRows { columns: Vec::new(), rows: Vec::new() },
    };
    let json_str = super::dispatch::rows_to_json(&qrows);
    let json_h = parse_json_str(&json_str).map(alloc_json).unwrap_or(0);
    write_ret(rets_ptr, 0, json_h);
    json_h
}

pub fn dispatch_pg_wire(op: u64, args_ptr: usize, rets_ptr: usize) -> Option<u64> {
    if op < RtOp::PgEncodeStartup as u64 || op > RtOp::PgQueryJson as u64 { return None; }
    if op == RtOp::PgEncodeStartup as u64 {
        let user = slice_to_str(read_arg(args_ptr, 0), read_arg(args_ptr, 1));
        let database = slice_to_str(read_arg(args_ptr, 2), read_arg(args_ptr, 3));
        let h = alloc_bytes(pg_encode_startup(user, database));
        write_ret(rets_ptr, 0, h);
        return Some(h);
    }
    if op == RtOp::PgEncodeQuery as u64 {
        let sql = slice_to_str(read_arg(args_ptr, 0), read_arg(args_ptr, 1));
        let params = read_vec_strs(read_arg(args_ptr, 2));
        let h = alloc_bytes(pg_encode_query(sql, &params));
        write_ret(rets_ptr, 0, h);
        return Some(h);
    }
    if op == RtOp::PgConnect as u64 {
        let url = slice_to_str(read_arg(args_ptr, 0), read_arg(args_ptr, 1));
        return Some(handle_pg_connect(url, rets_ptr));
    }
    let h = read_arg(args_ptr, 0) as usize;
    let sql = slice_to_str(read_arg(args_ptr, 1), read_arg(args_ptr, 2));
    let p_h = read_arg(args_ptr, 3);
    if op == RtOp::PgExec as u64 { return Some(handle_pg_exec(h, sql, p_h, rets_ptr)); }
    if op == RtOp::PgQueryJson as u64 { return Some(handle_pg_query_json(h, sql, p_h, rets_ptr)); }
    None
}
