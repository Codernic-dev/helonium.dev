// SPDX-License-Identifier: Apache-2.0

use crate::ir::{Inst, IrModule};

/// Maps the exact `RtOp` footprint of an IR module to a minimal `helo-host` Cargo feature profile.
pub fn select_host_profile(ir: &IrModule) -> &'static str {
    let (mut need_http, mut need_db, mut need_ai) = (false, false, false);
    for f in &ir.funcs {
        for ins in &f.insts {
            if let Inst::RtCall { op, .. } = *ins {
                match op {
                    510..=519 | 531..=537 | 580..=590 => need_http = true,
                    542..=545 | 596..=605 => need_db = true,
                    120..=139 | 230..=269 | 435..=439 | 444..=479 | 546..=557 => need_ai = true,
                    _ => {}
                }
            }
        }
    }
    match (need_http, need_db, need_ai) {
        (false, false, false) => "core",
        (true, false, false) => "net",
        (false, true, false) => "data",
        (false, false, true) => "ai",
        _ => "full",
    }
}
