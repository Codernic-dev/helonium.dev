// SPDX-License-Identifier: Apache-2.0

use std::collections::{HashMap, VecDeque};
use std::sync::{Arc, Condvar, Mutex, OnceLock};

use super::pg_tcp::PgTcpConn;
use super::tx_params::bind_sql_params;
use super::types::{dbs, DbInstance, QueryRows};
use crate::rt::ffi::{read_arg, slice_to_str, write_ret};
use crate::rt::json::{alloc_json, parse_json_str};
use crate::rt::RtOp;

enum PoolKind {
    Local(Mutex<DbInstance>),
    Tcp(Arc<(Mutex<VecDeque<PgTcpConn>>, Condvar)>),
}

pub(super) enum PoolBackend {
    Local(HashMap<String, String>, HashMap<String, super::types::Table>),
    Tcp(PgTcpConn),
}

pub(super) struct PgPool {
    conn_str: String,
    max_conns: usize,
    kind: PoolKind,
    stmt_cache: Mutex<HashMap<String, String>>,
}

static PG_POOLS: OnceLock<Mutex<Vec<Option<Arc<PgPool>>>>> = OnceLock::new();

fn pg_pools() -> &'static Mutex<Vec<Option<Arc<PgPool>>>> {
    PG_POOLS.get_or_init(|| Mutex::new(vec![None]))
}

pub fn open_db_pool(path: &str, _pool_size: i64) -> u64 {
    let inst = DbInstance::open(path);
    let mut g = dbs().lock().unwrap_or_else(|e| e.into_inner());
    let id = g.len() as u64;
    g.push(Some(inst));
    id
}

pub fn open_pg_pool(conn_str: &str, max_conns: i64) -> u64 {
    let cap = (max_conns.max(1) as usize).min(64);
    let kind = if conn_str == "pg://memory" || conn_str == "postgres://memory" {
        PoolKind::Local(Mutex::new(DbInstance::open(":memory:")))
    } else if let Some(path) = conn_str.strip_prefix("pg://file:") {
        PoolKind::Local(Mutex::new(DbInstance::open(path)))
    } else {
        let Ok(first) = PgTcpConn::connect(conn_str) else { return u64::MAX; };
        let mut q = VecDeque::with_capacity(cap);
        q.push_back(first);
        PoolKind::Tcp(Arc::new((Mutex::new(q), Condvar::new())))
    };
    let pool = Arc::new(PgPool {
        conn_str: conn_str.to_string(),
        max_conns: cap,
        kind,
        stmt_cache: Mutex::new(HashMap::with_capacity(16)),
    });
    let mut g = pg_pools().lock().unwrap_or_else(|e| e.into_inner());
    let id = g.len() as u64;
    g.push(Some(pool));
    id
}

pub(super) fn checkout_pool_backend(pool_id: usize) -> Option<(Arc<PgPool>, PoolBackend)> {
    let pool = pg_pools().lock().unwrap_or_else(|e| e.into_inner()).get(pool_id).and_then(Clone::clone)?;
    let backend = match &pool.kind {
        PoolKind::Local(db_m) => {
            let db = db_m.lock().unwrap_or_else(|e| e.into_inner());
            PoolBackend::Local(db.kv.clone(), db.tables.clone())
        }
        PoolKind::Tcp(qcv) => {
            let existing = qcv.0.lock().unwrap_or_else(|e| e.into_inner()).pop_front();
            let conn = match existing {
                Some(c) => c,
                None => PgTcpConn::connect(&pool.conn_str).ok()?,
            };
            PoolBackend::Tcp(conn)
        }
    };
    Some((pool, backend))
}

pub(super) fn return_pool_conn(pool: &PgPool, conn: PgTcpConn) {
    if let PoolKind::Tcp(qcv) = &pool.kind {
        let mut g = qcv.0.lock().unwrap_or_else(|e| e.into_inner());
        if g.len() < pool.max_conns { g.push_back(conn); }
        qcv.1.notify_one();
    }
}

pub(super) fn commit_local_pool(
    pool: &PgPool, kv: HashMap<String, String>, tables: HashMap<String, super::types::Table>,
) {
    if let PoolKind::Local(db_m) = &pool.kind {
        let mut db = db_m.lock().unwrap_or_else(|e| e.into_inner());
        db.kv = kv;
        db.tables = tables;
        db.flush();
    }
}

fn run_tcp_pool(
    pool: &PgPool,
    qcv: &Arc<(Mutex<VecDeque<PgTcpConn>>, Condvar)>,
    sql: &str,
    params: &[String],
) -> Result<(i64, QueryRows), String> {
    let conn = qcv.0.lock().unwrap_or_else(|e| e.into_inner()).pop_front();
    let had_cached = conn.is_some();
    let mut c = match conn {
        Some(existing) => existing,
        None => PgTcpConn::connect(&pool.conn_str)?,
    };
    let mut res = c.exec_extended(sql, params);
    if res.is_err() && had_cached {
        if let Ok(mut fresh) = PgTcpConn::connect(&pool.conn_str) {
            res = fresh.exec_extended(sql, params);
            if res.is_ok() {
                return_pool_conn(pool, fresh);
                return res;
            }
        }
    }
    if res.is_ok() {
        return_pool_conn(pool, c);
    }
    res
}

pub fn pg_pool_exec_or_query(
    pool_id: usize,
    sql: &str,
    params: &[String],
    is_query: bool,
) -> (i64, String) {
    let pool = pg_pools().lock().unwrap_or_else(|e| e.into_inner()).get(pool_id).and_then(Clone::clone);
    let Some(pool) = pool else { return (-1, "[]".to_string()); };
    let cached = pool.stmt_cache.lock().unwrap_or_else(|e| e.into_inner())
        .entry(sql.to_string()).or_insert_with(|| sql.to_string()).clone();
    match &pool.kind {
        PoolKind::Local(db_m) => {
            let mut db = db_m.lock().unwrap_or_else(|e| e.into_inner());
            let bound = bind_sql_params(&cached, params);
            if !is_query {
                let aff = db.exec_sql(&bound);
                db.flush();
                return (aff, "[]".to_string());
            }
            let rows = db.query_sql(&bound);
            (rows.rows.len() as i64, super::dispatch::rows_to_json(&rows))
        }
        PoolKind::Tcp(qcv) => match run_tcp_pool(&pool, qcv, &cached, params) {
            Ok((n, rows)) if !is_query => (n.max(0), format!("{{\"count\":{}}}", rows.rows.len())),
            Ok((_, rows)) => (rows.rows.len() as i64, super::dispatch::rows_to_json(&rows)),
            Err(_) => (-1, "[]".to_string()),
        },
    }
}

pub(super) fn dispatch_pool(op: u64, args_ptr: usize, rets_ptr: usize) -> Option<u64> {
    let a = |i: usize| read_arg(args_ptr, i);
    let rc = match op {
        x if x == RtOp::DbOpenPool as u64 => open_db_pool(slice_to_str(a(0), a(1)), a(2) as i64),
        x if x == RtOp::PgPoolConnect as u64 => open_pg_pool(slice_to_str(a(0), a(1)), a(2) as i64),
        x if x == RtOp::PgPoolExec as u64 => {
            let params = crate::rt::containers::read_vec_strs(a(3));
            pg_pool_exec_or_query(a(0) as usize, slice_to_str(a(1), a(2)), &params, false).0 as u64
        }
        x if x == RtOp::PgPoolQueryJson as u64 => {
            let params = crate::rt::containers::read_vec_strs(a(3));
            let (_, j) = pg_pool_exec_or_query(a(0) as usize, slice_to_str(a(1), a(2)), &params, true);
            parse_json_str(&j).map(alloc_json).unwrap_or(0)
        }
        _ => return None,
    };
    write_ret(rets_ptr, 0, rc);
    Some(rc)
}
