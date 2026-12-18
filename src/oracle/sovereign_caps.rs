// SPDX-License-Identifier: Apache-2.0

use crate::ast::FnDecl;
use crate::coc::{CAP_AI, CAP_DB, CAP_FFI, CAP_FS, CAP_NET, CAP_UI};
use crate::loader::LoadedProject;
use crate::sema::{CallKind, CheckedFn, CheckedProgram};
use crate::span::Diagnostic;

fn op_requires_cap(op: u32) -> Option<(u32, &'static str)> {
    match op {
        24 | 102 | 151 | 270..=279 | 379..=383 | 420..=423 | 490 => Some((crate::coc::CAP_SYS, "sys")),
        25 | 26 | 368..=370 => Some((crate::coc::CAP_STDIO, "stdio")),
        27 | 30..=39 | 260..=261 | 376..=378 => Some((CAP_FS, "fs")),
        60..=79 | 340..=344 | 347..=349 | 352..=355 | 542..=545 | 596..=601 | 605 => Some((CAP_DB, "db")),
        80..=99 | 320 | 328..=331 | 510..=518 | 531..=537 | 580..=588 => Some((CAP_NET, "net")),
        100..=101 | 360..=362 => Some((crate::coc::CAP_TIME, "time")),
        120..=125 | 140..=145 | 153..=155 => Some((CAP_AI, "ai")),
        156 => Some((CAP_FFI, "ffi")),
        190..=198 => Some((CAP_UI, "ui")),
        311 | 365 => Some((crate::coc::CAP_RNG, "rng")),
        366 => Some((crate::coc::CAP_TIME | crate::coc::CAP_RNG, "time")),
        430..=434 => Some((crate::coc::CAP_GPU, "gpu")),
        _ => None,
    }
}

pub(super) fn check_o502_capabilities(
    project: &LoadedProject,
    checked: &CheckedProgram,
    diags: &mut Vec<Diagnostic>,
) {
    for (fi, fdecl) in project.ast.funcs.iter().enumerate() {
        if fdecl.span == crate::span::Span::new(0, 0) {
            continue;
        }
        let mod_id = fdecl.mod_id.0 as usize;
        let file_cap_mask = project
            .source_map
            .files
            .get(mod_id)
            .map(|f| f.cap_mask)
            .unwrap_or(crate::coc::CAP_ALL);
        let eff_mask = fdecl.cap_mask.map_or(file_cap_mask, |fc| fc & file_cap_mask);
        let cf = &checked.funcs[fi];
        check_func_capabilities(fdecl, cf, eff_mask, diags);
    }
}

fn check_func_capabilities(
    fdecl: &FnDecl, cf: &CheckedFn, cap_mask: u32, diags: &mut Vec<Diagnostic>,
) {
    for meta in &cf.expr_meta {
        match meta.call {
            Some(CallKind::Rt { op, .. }) => {
                check_rt_cap(fdecl, op as u32, cap_mask, diags);
            }
            Some(CallKind::ExternC { .. }) if (cap_mask & CAP_FFI) == 0 => {
                diags.push(
                    Diagnostic::error(
                        "O502",
                        fdecl.name_span,
                        "Oracle Capability Violation: extern \"C\" call requires `ffi` capability not granted to this module",
                    )
                    .with_help("declare `#[capabilities(ffi)]` or add `ffi` to package capabilities"),
                );
            }
            _ => {}
        }
    }
}

fn check_rt_cap(fdecl: &FnDecl, op: u32, cap_mask: u32, diags: &mut Vec<Diagnostic>) {
    let Some((req, cap_name)) = op_requires_cap(op) else { return; };
    if (cap_mask & req) == req { return; }
    let missing = if (req & crate::coc::CAP_TIME) != 0 && (cap_mask & crate::coc::CAP_TIME) == 0 {
        "time"
    } else if (req & crate::coc::CAP_RNG) != 0 && (cap_mask & crate::coc::CAP_RNG) == 0 {
        "rng"
    } else {
        cap_name
    };
    diags.push(
        Diagnostic::error(
            "O502",
            fdecl.name_span,
            format!("Oracle Capability Violation: operation requires `{missing}` capability not granted to this module"),
        )
        .with_help(format!("declare `#[capabilities({missing})]` or add `{missing}` to package capabilities")),
    );
}
