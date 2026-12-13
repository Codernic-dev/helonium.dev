// SPDX-License-Identifier: Apache-2.0

use crate::rt::db::tokenizer::parse_sql_literal;
use crate::rt::db::types::Cell;

pub enum WherePred {
    All,
    Cmp {
        col_idx: usize,
        op: String,
        target: Cell,
    },
}

pub fn parse_where_clause(columns: &[String], toks: &[String]) -> WherePred {
    let Some(wpos) = toks.iter().position(|t| t.eq_ignore_ascii_case("WHERE")) else {
        return WherePred::All;
    };
    if wpos + 3 >= toks.len() {
        return WherePred::All;
    }
    let cname = &toks[wpos + 1];
    let op = toks[wpos + 2].clone();
    let val = if toks[wpos + 3] == "-" && wpos + 4 < toks.len() {
        parse_sql_literal(&format!("-{}", toks[wpos + 4]))
    } else {
        parse_sql_literal(&toks[wpos + 3])
    };
    if let Some(col_idx) = columns.iter().position(|c| c == cname) {
        WherePred::Cmp {
            col_idx,
            op,
            target: val,
        }
    } else {
        WherePred::All
    }
}

pub fn eval_where(pred: &WherePred, row: &[Cell]) -> bool {
    match pred {
        WherePred::All => true,
        WherePred::Cmp {
            col_idx,
            op,
            target,
        } => {
            let lhs = &row[*col_idx];
            match op.as_str() {
                "=" | "==" => lhs == target,
                "!=" | "<>" => lhs != target,
                "<" => lhs.as_i64() < target.as_i64(),
                "<=" => lhs.as_i64() <= target.as_i64(),
                ">" => lhs.as_i64() > target.as_i64(),
                ">=" => lhs.as_i64() >= target.as_i64(),
                _ => false,
            }
        }
    }
}
