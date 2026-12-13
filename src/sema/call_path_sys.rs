// SPDX-License-Identifier: Apache-2.0

use crate::ast::ExprId;
use crate::intern::Sym;
use crate::rt::RtOp;
use crate::span::{Diagnostic, Span};

use super::checker_core::FnChecker;
use super::scope_types::{CallKind, ReceiverBorrow};
use super::types::TypeId;

fn lookup_sys_op(
    mname: &str,
    slice_ro: TypeId,
    slice_rw: TypeId,
    ref_vec_str: TypeId,
) -> Option<(RtOp, Vec<TypeId>, TypeId)> {
    Some(match mname {
        "region_alloc" => (RtOp::SysRegionAlloc, vec![TypeId::I64], TypeId::I64),
        "region_free" => (RtOp::SysRegionFree, vec![TypeId::I64], TypeId::BOOL),
        "region_as_slice" => (RtOp::SysRegionSlice, vec![TypeId::I64], slice_ro),
        "region_as_mut_slice" => (RtOp::SysRegionSlice, vec![TypeId::I64], slice_rw),
        "read_u8" => (RtOp::SysReadU8, vec![TypeId::I64, TypeId::I64], TypeId::I64),
        "write_u8" => (RtOp::SysWriteU8, vec![TypeId::I64, TypeId::I64, TypeId::I64], TypeId::UNIT),
        "read_i64_le" => (RtOp::SysReadI64Le, vec![TypeId::I64, TypeId::I64], TypeId::I64),
        "write_i64_le" => (RtOp::SysWriteI64Le, vec![TypeId::I64, TypeId::I64, TypeId::I64], TypeId::UNIT),
        "atomic_load" => (RtOp::SysAtomicLoad, vec![TypeId::I64], TypeId::I64),
        "atomic_store" => (RtOp::SysAtomicStore, vec![TypeId::I64, TypeId::I64], TypeId::UNIT),
        "atomic_cas" => (RtOp::SysAtomicCas, vec![TypeId::I64, TypeId::I64, TypeId::I64], TypeId::BOOL),
        "host_arch" => (RtOp::SysHostArch, vec![], TypeId::STR),
        "mmap_ro" => (RtOp::SysMmapRo, vec![TypeId::STR], TypeId::I64),
        "mmap_open" => (RtOp::SysMmapRo, vec![TypeId::STR], TypeId::MMAP_REGION),
        "mmap_as_slice" => (RtOp::SysMmapSlice, vec![TypeId::I64], slice_ro),
        "mmap_close" => (RtOp::SysMmapClose, vec![TypeId::I64], TypeId::BOOL),
        "shm_create" => (RtOp::SysShmCreate, vec![TypeId::STR, TypeId::I64], TypeId::I64),
        "shm_open" => (RtOp::SysShmOpen, vec![TypeId::STR, TypeId::I64], TypeId::I64),
        "shm_region_create" => (RtOp::SysShmCreate, vec![TypeId::STR, TypeId::I64], TypeId::SHM_REGION),
        "shm_region_open" => (RtOp::SysShmOpen, vec![TypeId::STR, TypeId::I64], TypeId::SHM_REGION),
        "shm_as_slice" => (RtOp::SysShmSlice, vec![TypeId::I64], slice_ro),
        "shm_as_mut_slice" => (RtOp::SysShmSlice, vec![TypeId::I64], slice_rw),
        "shm_close" => (RtOp::SysShmClose, vec![TypeId::I64, TypeId::BOOL], TypeId::BOOL),
        "exec" => (RtOp::SysExec, vec![TypeId::STR, ref_vec_str], TypeId::JSON),
        "exec_in" => (RtOp::SysExecIn, vec![TypeId::STR, ref_vec_str, TypeId::STR], TypeId::JSON),
        "exec_stdin" => (RtOp::SysExecStdin, vec![TypeId::STR, ref_vec_str, TypeId::STR, TypeId::STR], TypeId::JSON),
        "exec_status" => (RtOp::SysExecStatus, vec![TypeId::STR, ref_vec_str], TypeId::I64),
        _ => return None,
    })
}

impl<'a> FnChecker<'a> {
    pub(super) fn check_sys_path_calls(
        &mut self, eid: ExprId, ns: Sym, sp: Span, mname: &str, args: &[ExprId],
    ) -> Option<TypeId> {
        if ns != self.interner.kw.mod_sys && self.interner.resolve(ns) != "sys" { return None; }
        let slice_ro = self.env.get_slice(TypeId::U8, false).unwrap_or(TypeId::ERROR);
        let slice_rw = self.env.get_slice(TypeId::U8, true).unwrap_or(TypeId::ERROR);
        let ref_vec_str = self.env.get_ref(TypeId::VEC_STR, false).unwrap_or(TypeId::ERROR);
        let Some((op, params, ret)) = lookup_sys_op(mname, slice_ro, slice_rw, ref_vec_str) else {
            self.diags.push(Diagnostic::error("E0425", sp, format!("unknown `sys::` function `{mname}`")));
            return Some(TypeId::ERROR);
        };
        self.check_args_exact(sp, mname, args, &params);
        self.out.meta_mut(eid).call = Some(CallKind::Rt { op, extra_const0: None, recv_mode: ReceiverBorrow::None });
        Some(ret)
    }
}
