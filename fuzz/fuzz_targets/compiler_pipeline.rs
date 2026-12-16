// SPDX-License-Identifier: Apache-2.0
#![no_main]

use helonium::ir::verify::verify_ir_module;
use helonium::{check_source_verified, verify_source_in_memory, VerifyOptions};
use libfuzzer_sys::fuzz_target;

fuzz_target!(|data: &[u8]| {
    let Ok(src) = std::str::from_utf8(data) else {
        return;
    };
    let _ = verify_source_in_memory(src, &VerifyOptions::default());
    if let Ok((_, verified_ir)) = check_source_verified(src) {
        if let Err(err) = verify_ir_module(verified_ir.ir()) {
            panic!("VerifiedIr must pass structural IR verification: {err}");
        }
    }
});
