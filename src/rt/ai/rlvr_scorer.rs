// SPDX-License-Identifier: Apache-2.0

use crate::rt::json::{alloc_json, JsonVal};
use crate::span::DiagSeverity;
use crate::verify::{verify_source_in_memory, VerifyOptions};

pub fn score_rlvr_source(src: &str) -> u64 {
    let opts = VerifyOptions::default();
    let rep = verify_source_in_memory(src, &opts);
    let err_count = rep.diagnostics.iter().filter(|d| matches!(d.severity, DiagSeverity::Error)).count() as i64;
    let warn_count = rep.diagnostics.iter().filter(|d| !matches!(d.severity, DiagSeverity::Error)).count() as i64;
    let compiles = rep.ok && err_count == 0;
    let oracle_clean = compiles && warn_count == 0;
    let score = if oracle_clean {
        1.0f64
    } else if compiles {
        (0.85f64 - (warn_count as f64) * 0.05).max(0.25)
    } else {
        (0.20f64 - (err_count as f64) * 0.05).max(0.0)
    };
    let obj = vec![
        ("compiles".to_string(), JsonVal::Bool(compiles)),
        ("oracle_clean".to_string(), JsonVal::Bool(oracle_clean)),
        ("error_count".to_string(), JsonVal::Int(err_count)),
        ("warning_count".to_string(), JsonVal::Int(warn_count)),
        ("score".to_string(), JsonVal::Float(score)),
    ];
    alloc_json(JsonVal::Object(obj))
}
