// SPDX-License-Identifier: Apache-2.0

use std::collections::HashMap;
use std::path::PathBuf;
use std::sync::{Mutex, OnceLock};

use crate::rt::json::JsonVal;

#[derive(Clone, Debug, PartialEq)]
pub enum Cell {
    Null,
    Int(i64),
    Text(String),
    Bool(bool),
}

impl Cell {
    pub fn as_i64(&self) -> i64 {
        match self {
            Cell::Int(n) => *n,
            Cell::Bool(b) => i64::from(*b),
            Cell::Text(s) => s.parse().unwrap_or(0),
            Cell::Null => 0,
        }
    }

    pub fn as_str(&self) -> String {
        match self {
            Cell::Text(s) => s.clone(),
            Cell::Int(n) => n.to_string(),
            Cell::Bool(b) => b.to_string(),
            Cell::Null => String::new(),
        }
    }

    pub fn to_json(&self) -> JsonVal {
        match self {
            Cell::Null => JsonVal::Null,
            Cell::Int(n) => JsonVal::Int(*n),
            Cell::Text(s) => JsonVal::Str(s.clone()),
            Cell::Bool(b) => JsonVal::Bool(*b),
        }
    }
}

#[derive(Clone, Debug)]
pub struct Table {
    pub columns: Vec<String>,
    pub rows: Vec<Vec<Cell>>,
}

pub struct DbInstance {
    pub path: Option<PathBuf>,
    pub kv: HashMap<String, String>,
    pub tables: HashMap<String, Table>,
}

#[derive(Clone, Debug)]
pub struct QueryRows {
    pub columns: Vec<String>,
    pub rows: Vec<Vec<Cell>>,
}

static DB_POOL: OnceLock<Mutex<Vec<Option<DbInstance>>>> = OnceLock::new();
static ROWS_POOL: OnceLock<Mutex<Vec<QueryRows>>> = OnceLock::new();

pub fn dbs() -> &'static Mutex<Vec<Option<DbInstance>>> {
    DB_POOL.get_or_init(|| {
        let mut v = Vec::with_capacity(16);
        v.push(None);
        Mutex::new(v)
    })
}

pub fn rows_pool() -> &'static Mutex<Vec<QueryRows>> {
    ROWS_POOL.get_or_init(|| {
        let mut v = Vec::with_capacity(64);
        v.push(QueryRows {
            columns: Vec::new(),
            rows: Vec::new(),
        });
        Mutex::new(v)
    })
}
