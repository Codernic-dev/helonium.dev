// SPDX-License-Identifier: Apache-2.0

use crate::ast::ExprId;
use crate::rt::RtOp;
use crate::span::Span;

use super::checker_core::FnChecker;
use super::scope_types::CallKind;
use super::types::TypeId;

impl<'a> FnChecker<'a> {
    fn check_bytes_slice_view(
        &mut self, eid: ExprId, mname: &str, deref_count: u8,
        behind_immut: bool, recv_sp: Span, method_span: Span, args: &[ExprId],
    ) -> Option<TypeId> {
        let (elem, is_mut, stride) = match mname {
            "as_slice" => (TypeId::U8, false, 1u64),
            "as_mut_slice" => (TypeId::U8, true, 1u64),
            "as_i8_slice" => (TypeId::I8, false, 1u64),
            "as_i32_slice" => (TypeId::I32, false, 4u64),
            "as_mut_i32_slice" => (TypeId::I32, true, 4u64),
            "as_i64_slice" => (TypeId::I64, false, 8u64),
            "as_mut_i64_slice" => (TypeId::I64, true, 8u64),
            "as_f32_slice" => (TypeId::F32, false, 4u64),
            "as_mut_f32_slice" => (TypeId::F32, true, 4u64),
            "as_f64_slice" => (TypeId::F64, false, 8u64),
            "as_mut_f64_slice" => (TypeId::F64, true, 8u64),
            _ => return None,
        };
        self.check_args_exact(method_span, mname, args, &[]);
        let need = if is_mut { 2 } else { 1 };
        let rm = self.make_recv_mode(need, deref_count, behind_immut, mname, recv_sp);
        self.out.meta_mut(eid).call = Some(CallKind::Rt { op: RtOp::BytesAsSlice, extra_const0: Some(stride), recv_mode: rm });
        Some(self.env.get_slice(elem, is_mut).unwrap_or(TypeId::ERROR))
    }

    pub(super) fn check_bytes_method(
        &mut self, eid: ExprId, mname: &str, deref_count: u8,
        behind_immut: bool, recv_sp: Span, method_span: Span, args: &[ExprId],
    ) -> Option<TypeId> {
        self.out.uses_rt = true;
        if let Some(ty) = self.check_bytes_slice_view(eid, mname, deref_count, behind_immut, recv_sp, method_span, args) {
            return Some(ty);
        }
        let ref_bytes = self.env.get_ref(TypeId::BYTES, false).unwrap_or(TypeId::BYTES);
        let (need, op, params, ret): (u8, RtOp, Vec<TypeId>, TypeId) = match mname {
            "len" => (1, RtOp::BytesLen, vec![], TypeId::I64),
            "is_empty" => (1, RtOp::BytesIsEmpty, vec![], TypeId::BOOL),
            "push" => (2, RtOp::BytesPush, vec![TypeId::I64], TypeId::UNIT),
            "get" => (1, RtOp::BytesGet, vec![TypeId::I64], TypeId::I64),
            "set" => (2, RtOp::BytesSet, vec![TypeId::I64, TypeId::I64], TypeId::UNIT),
            "extend" => (2, RtOp::BytesExtend, vec![ref_bytes], TypeId::UNIT),
            "slice" => (1, RtOp::BytesSlice, vec![TypeId::I64, TypeId::I64], TypeId::BYTES),
            "to_utf8" => (1, RtOp::BytesToUtf8, vec![], TypeId::STR),
            "to_hex" => (1, RtOp::BytesToHex, vec![], TypeId::STR),
            "blake3_hex" => (1, RtOp::BytesBlake3, vec![], TypeId::STR),
            "clone_buf" => (1, RtOp::BytesClone, vec![], TypeId::BYTES),
            "deflate" => (1, RtOp::BytesDeflate, vec![], TypeId::BYTES),
            "inflate" => (1, RtOp::BytesInflate, vec![], TypeId::BYTES),
            "lz4_pack" => (1, RtOp::BytesLz4Pack, vec![], TypeId::BYTES),
            "lz4_unpack" => (1, RtOp::BytesLz4Unpack, vec![], TypeId::BYTES),
            _ => return None,
        };
        self.check_args_exact(method_span, mname, args, &params);
        let rm = self.make_recv_mode(need, deref_count, behind_immut, mname, recv_sp);
        self.out.meta_mut(eid).call = Some(CallKind::Rt { op, extra_const0: None, recv_mode: rm });
        Some(ret)
    }
}
