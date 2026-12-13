// SPDX-License-Identifier: Apache-2.0

use std::collections::HashMap;
use std::fs;
use std::path::PathBuf;

use crate::rt::db::types::{Cell, DbInstance, Table};
use crate::rt::json::{parse_json_str, stringify_val, JsonVal};

fn serialize_kv(kv: &HashMap<String, String>) -> JsonVal {
    let mut entries: Vec<(String, JsonVal)> = kv
        .iter()
        .map(|(k, v)| (k.clone(), JsonVal::Str(v.clone())))
        .collect();
    entries.sort_by(|a, b| a.0.cmp(&b.0));
    JsonVal::Object(entries)
}

fn serialize_tables(tables: &HashMap<String, Table>) -> JsonVal {
    let mut tbl_entries: Vec<(String, JsonVal)> = Vec::new();
    for (tname, tbl) in tables {
        let cols = JsonVal::Array(tbl.columns.iter().cloned().map(JsonVal::Str).collect());
        let rlist = JsonVal::Array(
            tbl.rows
                .iter()
                .map(|r| JsonVal::Array(r.iter().map(Cell::to_json).collect()))
                .collect(),
        );
        tbl_entries.push((
            tname.clone(),
            JsonVal::Object(vec![("cols".to_string(), cols), ("rows".to_string(), rlist)]),
        ));
    }
    tbl_entries.sort_by(|a, b| a.0.cmp(&b.0));
    JsonVal::Object(tbl_entries)
}

fn deserialize_cells(arr: Vec<JsonVal>) -> Vec<Vec<Cell>> {
    let mut rows = Vec::new();
    for r in arr {
        if let JsonVal::Array(cells) = r {
            rows.push(
                cells
                    .into_iter()
                    .map(|jv| match jv {
                        JsonVal::Int(n) => Cell::Int(n),
                        JsonVal::Str(s) => Cell::Text(s),
                        JsonVal::Bool(b) => Cell::Bool(b),
                        _ => Cell::Null,
                    })
                    .collect(),
            );
        }
    }
    rows
}

fn deserialize_table(fields: Vec<(String, JsonVal)>) -> Table {
    let mut columns = Vec::new();
    let mut rows = Vec::new();
    for (fk, fv) in fields {
        if fk == "cols" {
            if let JsonVal::Array(arr) = fv {
                for c in arr {
                    if let JsonVal::Str(cs) = c {
                        columns.push(cs);
                    }
                }
            }
        } else if fk == "rows" {
            if let JsonVal::Array(arr) = fv {
                rows = deserialize_cells(arr);
            }
        }
    }
    Table { columns, rows }
}

impl DbInstance {
    pub fn open(path_str: &str) -> Self {
        if path_str.is_empty() || path_str == ":memory:" {
            return Self {
                path: None,
                kv: HashMap::new(),
                tables: HashMap::new(),
            };
        }
        let path = PathBuf::from(path_str);
        let mut inst = Self {
            path: Some(path.clone()),
            kv: HashMap::new(),
            tables: HashMap::new(),
        };
        if let Ok(raw) = fs::read_to_string(&path) {
            inst.deserialize(&raw);
        }
        inst
    }

    pub fn flush(&self) {
        let Some(path) = &self.path else { return };
        let serialized = self.serialize();
        let tmp = path.with_extension("helo_tmp");
        if fs::write(&tmp, serialized.as_bytes()).is_ok() {
            let _ = fs::rename(&tmp, path);
        }
    }

    pub fn serialize(&self) -> String {
        let root = JsonVal::Object(vec![
            ("kv".to_string(), serialize_kv(&self.kv)),
            ("tables".to_string(), serialize_tables(&self.tables)),
        ]);
        let mut out = String::new();
        stringify_val(&root, &mut out);
        out
    }

    pub fn deserialize(&mut self, raw: &str) {
        let Some(JsonVal::Object(root)) = parse_json_str(raw) else {
            return;
        };
        for (section, val) in root {
            if section == "kv" {
                if let JsonVal::Object(entries) = val {
                    for (k, v) in entries {
                        if let JsonVal::Str(s) = v {
                            self.kv.insert(k, s);
                        }
                    }
                }
            } else if section == "tables" {
                if let JsonVal::Object(tbls) = val {
                    for (tname, tval) in tbls {
                        if let JsonVal::Object(fields) = tval {
                            self.tables.insert(tname, deserialize_table(fields));
                        }
                    }
                }
            }
        }
    }
}
