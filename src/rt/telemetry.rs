// SPDX-License-Identifier: Apache-2.0

use std::collections::BTreeMap;
use std::sync::{Mutex, OnceLock};

use crate::rt::ffi::{read_arg, slice_to_str, write_ret};
use crate::rt::json::{escape_json_string, stringify_val};
use crate::rt::store::alloc_rt_str;

static LOG_BUF: OnceLock<Mutex<Vec<String>>> = OnceLock::new();
static COUNTERS: OnceLock<Mutex<BTreeMap<String, i64>>> = OnceLock::new();

fn log_buf() -> &'static Mutex<Vec<String>> {
    LOG_BUF.get_or_init(|| Mutex::new(Vec::new()))
}

fn counters() -> &'static Mutex<BTreeMap<String, i64>> {
    COUNTERS.get_or_init(|| Mutex::new(BTreeMap::new()))
}

fn stringify_fields(h: u64) -> String {
    let g = crate::rt::json::value::table().lock().unwrap_or_else(|e| e.into_inner());
    if let Some(val) = g.get(h as usize) {
        let mut s = String::new();
        stringify_val(val, &mut s);
        s
    } else {
        "{}".to_string()
    }
}

pub fn log_structured(level_code: u64, msg: &str, fields_h: u64) {
    let level = match level_code {
        1 => "WARN",
        2 => "ERROR",
        _ => "INFO",
    };
    let fields = stringify_fields(fields_h);
    let line = format!(
        "{{\"level\":\"{}\",\"msg\":\"{}\",\"fields\":{}}}",
        level,
        escape_json_string(msg),
        fields
    );
    let mut buf = log_buf().lock().unwrap_or_else(|e| e.into_inner());
    buf.push(line);
}

pub fn metric_counter_inc(name: &str, delta: i64) {
    let mut map = counters().lock().unwrap_or_else(|e| e.into_inner());
    *map.entry(name.to_string()).or_insert(0) += delta;
}

pub fn metric_snapshot_json() -> String {
    let counters_json = {
        let map = counters().lock().unwrap_or_else(|e| e.into_inner());
        let mut s = String::from("{");
        for (i, (k, v)) in map.iter().enumerate() {
            if i > 0 { s.push(','); }
            s.push('"');
            s.push_str(&escape_json_string(k));
            s.push_str("\":");
            s.push_str(&v.to_string());
        }
        s.push('}');
        s
    };
    let logs_json = {
        let buf = log_buf().lock().unwrap_or_else(|e| e.into_inner());
        let mut s = String::from("[");
        for (i, line) in buf.iter().enumerate() {
            if i > 0 { s.push(','); }
            s.push_str(line);
        }
        s.push(']');
        s
    };
    format!("{{\"counters\":{},\"logs\":{}}}", counters_json, logs_json)
}

pub fn dispatch(op: u64, args_ptr: usize, rets_ptr: usize) -> u64 {
    let a = |i| read_arg(args_ptr, i);
    match op {
        368 => {
            log_structured(a(0), slice_to_str(a(1), a(2)), a(3));
        }
        369 => {
            metric_counter_inc(slice_to_str(a(0), a(1)), a(2) as i64);
        }
        370 => {
            let (p, l) = alloc_rt_str(metric_snapshot_json());
            write_ret(rets_ptr, 0, p);
            write_ret(rets_ptr, 1, l);
        }
        _ => {}
    }
    0
}
