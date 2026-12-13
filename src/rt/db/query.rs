// SPDX-License-Identifier: Apache-2.0

use crate::rt::db::filter::{eval_where, parse_where_clause};
use crate::rt::db::tokenizer::tokenize_sql;
use crate::rt::db::types::{Cell, DbInstance, QueryRows};

fn parse_select_targets(toks: &[String]) -> Option<(Vec<String>, String, usize)> {
    if toks.first().map(|s| s.eq_ignore_ascii_case("SELECT")) != Some(true) {
        return None;
    }
    let mut i = 1;
    let mut proj = Vec::new();
    while i < toks.len() && !toks[i].eq_ignore_ascii_case("FROM") {
        if toks[i] != "," { proj.push(toks[i].clone()); }
        i += 1;
    }
    if toks.get(i).map(|s| s.eq_ignore_ascii_case("FROM")) != Some(true) {
        return None;
    }
    i += 1;
    let tname = toks.get(i)?.clone();
    Some((proj, tname, i + 1))
}

fn parse_order_limit(
    toks: &[String],
    cols: &[String],
    start: usize,
) -> (Option<(usize, bool)>, Option<usize>) {
    let mut order = None;
    let mut limit = None;
    let mut k = start;
    while k < toks.len() {
        if toks[k].eq_ignore_ascii_case("ORDER")
            && toks.get(k + 1).map(|s| s.eq_ignore_ascii_case("BY")) == Some(true)
        {
            if let Some(cname) = toks.get(k + 2) {
                if let Some(cidx) = cols.iter().position(|c| c == cname) {
                    let desc = toks.get(k + 3).map(|s| s.eq_ignore_ascii_case("DESC")).unwrap_or(false);
                    order = Some((cidx, desc));
                }
            }
        } else if toks[k].eq_ignore_ascii_case("LIMIT") {
            if let Some(nstr) = toks.get(k + 1) { limit = nstr.parse().ok(); }
        }
        k += 1;
    }
    (order, limit)
}

fn sort_and_limit(
    mut rows: Vec<Vec<Cell>>,
    order: Option<(usize, bool)>,
    limit: Option<usize>,
) -> Vec<Vec<Cell>> {
    if let Some((cidx, desc)) = order {
        rows.sort_by(|a, b| {
            let ord = match (&a[cidx], &b[cidx]) {
                (Cell::Int(x), Cell::Int(y)) => x.cmp(y),
                (x, y) => x.as_str().cmp(&y.as_str()),
            };
            if desc { ord.reverse() } else { ord }
        });
    }
    if let Some(lim) = limit { rows.truncate(lim); }
    rows
}

fn project_cols(tbl_cols: &[String], rows: Vec<Vec<Cell>>, proj: &[String]) -> QueryRows {
    if proj.len() == 1 && proj[0] == "*" {
        return QueryRows { columns: tbl_cols.to_vec(), rows };
    }
    let indices: Vec<usize> = proj
        .iter()
        .filter_map(|name| tbl_cols.iter().position(|c| c == name))
        .collect();
    let out_cols = indices.iter().map(|&idx| tbl_cols[idx].clone()).collect();
    let out_rows = rows
        .into_iter()
        .map(|r| indices.iter().map(|&idx| r[idx].clone()).collect())
        .collect();
    QueryRows { columns: out_cols, rows: out_rows }
}

impl DbInstance {
    pub fn query_sql(&self, sql: &str) -> QueryRows {
        let toks = tokenize_sql(sql);
        let empty = QueryRows { columns: Vec::new(), rows: Vec::new() };
        let Some((proj, tname, next_idx)) = parse_select_targets(&toks) else {
            return empty;
        };
        let Some(tbl) = self.tables.get(&tname) else { return empty; };
        let pred = parse_where_clause(&tbl.columns, &toks[next_idx..]);
        let (order, limit) = parse_order_limit(&toks, &tbl.columns, next_idx);
        let matched: Vec<Vec<Cell>> = tbl
            .rows
            .iter()
            .filter(|r| eval_where(&pred, r))
            .cloned()
            .collect();
        let limited = sort_and_limit(matched, order, limit);
        project_cols(&tbl.columns, limited, &proj)
    }
}
