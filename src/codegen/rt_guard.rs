// SPDX-License-Identifier: Apache-2.0

use super::{os_abi, Target};
use crate::ir::{Inst, IrModule};

fn rtop_name(op: u32) -> &'static str {
    match op {
        1..=19 => "task/channel",
        20..=49 => "str/fs",
        60..=79 | 340..=359 => "db",
        80..=99 | 320..=335 => "net/http",
        120..=159 => "ai/json/ffi",
        190..=199 => "ui",
        430..=439 => "gpu/simd",
        _ => "hosted_rt",
    }
}

pub fn collect_unsupported_freestanding_ops(ir: &IrModule, target: Target) -> Vec<String> {
    let mut found: Vec<String> = Vec::new();
    let check_tgt = if target == Target::MacosUniversal { Target::MacosX64 } else { target };
    for f in &ir.funcs {
        for inst in &f.insts {
            let tag = match inst {
                Inst::Spawn { .. } => Some("async::spawn".to_string()),
                Inst::RtCall { op, .. } if !os_abi::capability::is_supported_os_rt_op(check_tgt, *op) => {
                    Some(format!("{}#{op}", rtop_name(*op)))
                }
                _ => None,
            };
            if let Some(lbl) = tag {
                if !found.contains(&lbl) {
                    found.push(lbl);
                }
            }
        }
    }
    found
}

pub fn validate_rt_ops(ir: &IrModule, target: Target, hosted: bool) -> Result<(), String> {
    if !ir.uses_rt || hosted || os_abi::can_emit_freestanding_os(ir, target) {
        return Ok(());
    }
    let ops = collect_unsupported_freestanding_ops(ir, target);
    let detail = if ops.is_empty() { "hosted runtime dependency".to_string() } else { ops.join(", ") };
    Err(format!(
        "E0810: freestanding AOT target `{}` cannot emit hosted runtime operation(s) [{detail}]; rebuild with `--hosted` or run via `helo run`",
        target.name()
    ))
}
