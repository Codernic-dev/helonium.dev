// SPDX-License-Identifier: Apache-2.0

use std::fmt::Write;
use crate::ast::FnDecl;
use crate::intern::Interner;
use crate::sema::{CheckedFn, FuncId};
use super::types::Inst;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum IrParamKind {
    I64,
    I32,
    F32,
    F64,
    SliceU8,
    SliceI8,
    SliceI32,
    SliceF32,
    Ptr,
}

pub struct IrFunc {
    pub id: FuncId,
    pub name: String,
    pub is_main: bool,
    pub param_count: u32,
    pub param_kinds: Vec<IrParamKind>,
    pub vreg_count: u32,
    pub label_count: u32,
    pub local_stack_bytes: u32,
    pub src_file: String,
    pub src_line: u32,
    pub insts: Vec<Inst>,
}

pub struct IrModule {
    pub funcs: Vec<IrFunc>,
    pub main_func: Option<FuncId>,
    pub strings: Vec<Vec<u8>>,
    pub uses_rt: bool,
}

impl IrModule {
    pub fn dump(&self) -> String {
        let mut out = String::new();
        for (i, s) in self.strings.iter().enumerate() {
            let escaped = String::from_utf8_lossy(s)
                .replace('\\', "\\\\")
                .replace('\n', "\\n");
            let _ = writeln!(out, "const str.{} = \"{}\" ({} bytes)", i, escaped, s.len());
        }
        if !self.strings.is_empty() {
            out.push('\n');
        }
        for f in &self.funcs {
            let _ = writeln!(
                out,
                "fn @{} (params={}, stack={}B, vregs={}) {{",
                f.name, f.param_count, f.local_stack_bytes, f.vreg_count
            );
            for inst in &f.insts {
                match inst {
                    Inst::Label(l) => {
                        let _ = writeln!(out, "  L{}:", l.0);
                    }
                    _ => {
                        let _ = writeln!(out, "    {:?}", inst);
                    }
                }
            }
            let _ = writeln!(out, "}}\n");
        }
        out
    }
}

pub(super) fn build_extern_c_func(
    fdecl: &FnDecl,
    cf: &CheckedFn,
    interner: &Interner,
) -> IrFunc {
    IrFunc {
        id: cf.func_id,
        name: interner.resolve(fdecl.name).to_string(),
        is_main: false,
        param_count: 0,
        param_kinds: Vec::new(),
        vreg_count: 0,
        label_count: 0,
        local_stack_bytes: 0,
        src_file: String::new(),
        src_line: 1,
        insts: vec![Inst::Ret { val: None }],
    }
}
