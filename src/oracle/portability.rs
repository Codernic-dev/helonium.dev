// SPDX-License-Identifier: Apache-2.0

use crate::coc::{CAP_FFI, CAP_SYS};
use crate::loader::LoadedProject;
use crate::sema::{CheckedProgram, Ty, TypeId};
use crate::span::{Diagnostic, Span};

fn is_portable_kernel_ty(checked: &CheckedProgram, ty_id: TypeId) -> bool {
    match checked.env.ty(ty_id) {
        Ty::I8 | Ty::U8 | Ty::I32 | Ty::U32 | Ty::I64 | Ty::F32 | Ty::F64 | Ty::Bool => true,
        Ty::Slice { elem, .. } | Ty::Ref { inner: elem, .. } => matches!(
            checked.env.ty(*elem),
            Ty::I8 | Ty::U8 | Ty::I32 | Ty::U32 | Ty::I64 | Ty::F32 | Ty::F64 | Ty::Bool
        ),
        _ => false,
    }
}

pub fn check_o602_kernel_portability(
    project: &LoadedProject,
    checked: &CheckedProgram,
    diags: &mut Vec<Diagnostic>,
) {
    for (fi, fdecl) in project.ast.funcs.iter().enumerate() {
        if !fdecl.is_kernel {
            continue;
        }
        let sig = &checked.env.funcs[checked.funcs[fi].func_id.0 as usize];
        for (idx, &(_, param_ty, _)) in sig.params.iter().enumerate() {
            if !is_portable_kernel_ty(checked, param_ty) {
                let fname = project.interner.resolve(fdecl.name);
                diags.push(
                    Diagnostic::error(
                        "O602",
                        fdecl.name_span,
                        format!("Oracle GPU Kernel Portability Violation: parameter #{idx} of #[kernel] `{fname}` is not SIMT-portable across CUDA/SPIR-V/Metal/WGSL"),
                    )
                    .with_help("use numeric scalars (`i8`/`u8`/`i32`/`u32`/`i64`/`f32`/`f64`) or numeric slices (`&[T]`, `&mut [T]`)"),
                );
            }
        }
    }
}

pub fn check_o603_target_matrix(project: &LoadedProject, diags: &mut Vec<Diagnostic>) {
    let Some(ref manifest) = project.coc_manifest else {
        return;
    };
    let targets_web = manifest.targets.iter().any(|t| t == "wasm32-web" || t == "webgpu");
    if !targets_web {
        return;
    }
    let bad = (manifest.capabilities.bits & (CAP_SYS | CAP_FFI)) != 0;
    if bad {
        let sp = project.source_map.files.first().map_or(Span::new(0, 0), |f| Span::new(f.base_offset, f.base_offset));
        diags.push(
            Diagnostic::error(
                "O603",
                sp,
                "Oracle Target-Capability Matrix Violation: manifest declares `wasm32-web` target alongside host-only `sys`/`ffi` capabilities",
            )
            .with_help("isolate `sys`/`ffi` behind a `port` adapter or remove `wasm32-web` from `targets`"),
        );
    }
}
