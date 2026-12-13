// SPDX-License-Identifier: Apache-2.0

use crate::rt::db::filter::{eval_where, parse_where_clause};
use crate::rt::db::tokenizer::{parse_sql_literal, tokenize_sql};
use crate::rt::db::types::{Cell, DbInstance, Table};

fn parse_updates(tbl: &Table, toks: &[String], i: &mut usize) -> Vec<(usize, Cell)> {
    let mut updates = Vec::new();
    while *i + 2 < toks.len() && !toks[*i].eq_ignore_ascii_case("WHERE") {
        let cname = &toks[*i];
        if toks[*i + 1] == "=" {
            let val = parse_sql_literal(&toks[*i + 2]);
            if let Some(cidx) = tbl.columns.iter().position(|c| c == cname) {
                updates.push((cidx, val));
            }
            *i += 3;
            if toks.get(*i).map(String::as_str) == Some(",") { *i += 1; }
        } else {
            break;
        }
    }
    updates
}

fn parse_create_cols(toks: &[String], i: &mut usize) -> Vec<String> {
    let mut cols = Vec::new();
    while *i < toks.len() && toks[*i] != ")" {
        cols.push(toks[*i].clone());
        *i += 1;
        while *i < toks.len() && toks[*i] != "," && toks[*i] != ")" { *i += 1; }
        if *i < toks.len() && toks[*i] == "," { *i += 1; }
    }
    cols
}

fn parse_insert_cols(toks: &[String], i: &mut usize) -> Option<Vec<String>> {
    if toks.get(*i).map(String::as_str) != Some("(") { return None; }
    *i += 1;
    let mut cols = Vec::new();
    while *i < toks.len() && toks[*i] != ")" {
        if toks[*i] != "," { cols.push(toks[*i].clone()); }
        *i += 1;
    }
    *i += 1;
    Some(cols)
}

fn parse_insert_vals(toks: &[String], i: &mut usize) -> Vec<Cell> {
    let mut vals = Vec::new();
    while *i < toks.len() && toks[*i] != ")" {
        if toks[*i] == "," { *i += 1; continue; }
        if toks[*i] == "-" && *i + 1 < toks.len() {
            vals.push(parse_sql_literal(&format!("-{}", toks[*i + 1])));
            *i += 2;
        } else {
            vals.push(parse_sql_literal(&toks[*i]));
            *i += 1;
        }
    }
    vals
}

fn insert_row(tbl: &mut Table, target_cols: Option<Vec<String>>, vals: Vec<Cell>) {
    let mut full_row = vec![Cell::Null; tbl.columns.len()];
    if let Some(cols) = target_cols {
        for (ci, cname) in cols.iter().enumerate() {
            if let Some(pos) = tbl.columns.iter().position(|c| c == cname) {
                if let Some(val) = vals.get(ci) { full_row[pos] = val.clone(); }
            }
        }
    } else {
        for (idx, val) in vals.into_iter().enumerate() {
            if idx < full_row.len() { full_row[idx] = val; }
        }
    }
    tbl.rows.push(full_row);
}

impl DbInstance {
    fn exec_create(&mut self, toks: &[String]) -> i64 {
        let mut i = 1;
        if toks.get(i).map(|s| s.eq_ignore_ascii_case("TABLE")) != Some(true) { return 0; }
        i += 1;
        let mut if_not_exists = false;
        if i + 2 < toks.len() && toks[i].eq_ignore_ascii_case("IF")
            && toks[i + 1].eq_ignore_ascii_case("NOT") && toks[i + 2].eq_ignore_ascii_case("EXISTS") {
            if_not_exists = true;
            i += 3;
        }
        let Some(tname) = toks.get(i).cloned() else { return 0 };
        if if_not_exists && self.tables.contains_key(&tname) { return 0; }
        i += 1;
        if toks.get(i).map(String::as_str) != Some("(") { return 0; }
        i += 1;
        let columns = parse_create_cols(toks, &mut i);
        self.tables.insert(tname, Table { columns, rows: Vec::new() });
        1
    }

    fn exec_drop(&mut self, toks: &[String]) -> i64 {
        if toks.len() >= 3 && toks[1].eq_ignore_ascii_case("TABLE") {
            let Some(name) = toks.last() else { return 0 };
            i64::from(self.tables.remove(name).is_some())
        } else { 0 }
    }

    fn exec_insert(&mut self, toks: &[String]) -> i64 {
        if toks.get(1).map(|s| s.eq_ignore_ascii_case("INTO")) != Some(true) { return 0; }
        let Some(tname) = toks.get(2) else { return 0 };
        let Some(tbl) = self.tables.get_mut(tname) else { return 0 };
        let mut i = 3;
        let target_cols = parse_insert_cols(toks, &mut i);
        if toks.get(i).map(|s| s.eq_ignore_ascii_case("VALUES")) != Some(true) { return 0; }
        i += 1;
        if toks.get(i).map(String::as_str) != Some("(") { return 0; }
        i += 1;
        let vals = parse_insert_vals(toks, &mut i);
        insert_row(tbl, target_cols, vals);
        1
    }

    fn exec_delete(&mut self, toks: &[String]) -> i64 {
        if toks.get(1).map(|s| s.eq_ignore_ascii_case("FROM")) != Some(true) { return 0; }
        let Some(tname) = toks.get(2) else { return 0 };
        let Some(tbl) = self.tables.get_mut(tname) else { return 0 };
        let pred = parse_where_clause(&tbl.columns, &toks[3..]);
        let before = tbl.rows.len();
        tbl.rows.retain(|row| !eval_where(&pred, row));
        (before - tbl.rows.len()) as i64
    }

    fn exec_update(&mut self, toks: &[String]) -> i64 {
        let Some(tname) = toks.get(1) else { return 0 };
        if toks.get(2).map(|s| s.eq_ignore_ascii_case("SET")) != Some(true) { return 0; }
        let Some(tbl) = self.tables.get_mut(tname) else { return 0 };
        let mut i = 3;
        let updates = parse_updates(tbl, toks, &mut i);
        let pred = parse_where_clause(&tbl.columns, &toks[i..]);
        let mut count = 0i64;
        for row in &mut tbl.rows {
            if eval_where(&pred, row) {
                for (cidx, val) in &updates { row[*cidx] = val.clone(); }
                count += 1;
            }
        }
        count
    }

    pub fn exec_sql(&mut self, sql: &str) -> i64 {
        let toks = tokenize_sql(sql);
        if toks.is_empty() { return 0; }
        let affected = match toks[0].to_ascii_uppercase().as_str() {
            "CREATE" => self.exec_create(&toks),
            "INSERT" => self.exec_insert(&toks),
            "DELETE" => self.exec_delete(&toks),
            "UPDATE" => self.exec_update(&toks),
            "DROP" => self.exec_drop(&toks),
            _ => 0,
        };
        self.flush();
        affected
    }
}
