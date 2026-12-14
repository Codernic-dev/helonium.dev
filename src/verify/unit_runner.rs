// Copyright (c) Tadeop. All rights reserved.
// Proprietary and Confidential Source Code.

use std::sync::Mutex;

use crate::codegen::{self, Target};
use crate::ir::IrModule;
use crate::rt;
use crate::span::{diagnostics_to_json_array, Diagnostic, SourceMap, Span};

static UNIT_JIT_EXEC_LOCK: Mutex<()> = Mutex::new(());

pub fn run_unit_ir_in_memory(ir_mod: &IrModule, program_name: &str) -> Result<i32, Vec<Diagnostic>> {
    let blob = codegen::jit::emit_verified_hosted_blob_from_ir(ir_mod, Target::host())
        .map_err(|msg| vec![Diagnostic::error("E0601", Span::new(0, 0), msg)])?;
    let _guard = UNIT_JIT_EXEC_LOCK.lock().unwrap_or_else(|e| e.into_inner());
    crate::ensure_jit_plugin_compiler();
    rt::set_program_args(vec![program_name.to_string()]);
    rt::set_suppress_jit_stdout(true);
    let res = codegen::jit::execute_verified_hosted_module(&blob);
    rt::set_suppress_jit_stdout(false);
    res.map_err(|msg| vec![Diagnostic::error("E0602", Span::new(0, 0), msg)])
}

pub fn render_test_report_json(
    ok: bool,
    exit_code: i32,
    test_count: usize,
    mock_count: usize,
    diags: &[Diagnostic],
    sm: Option<&SourceMap>,
) -> String {
    format!(
        "{{\"ok\":{},\"exit_code\":{},\"test_count\":{},\"mock_count\":{},\"diagnostics\":{}}}",
        ok,
        exit_code,
        test_count,
        mock_count,
        diagnostics_to_json_array(sm, diags)
    )
}
