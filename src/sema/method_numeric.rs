// SPDX-License-Identifier: Apache-2.0

use crate::ast::ExprId;
use crate::rt::RtOp;
use crate::span::{Diagnostic, Span};

use super::checker_core::FnChecker;
use super::scope_types::{CallKind, IntrinsicOp, ReceiverBorrow};
use super::types::TypeId;

fn lookup_float_math_rt(base_ty: TypeId, mname: &str) -> Option<(RtOp, usize)> {
    if base_ty == TypeId::F64 {
        Some(match mname {
            "sin" => (RtOp::MathF64Sin, 0), "cos" => (RtOp::MathF64Cos, 0), "tan" => (RtOp::MathF64Tan, 0),
            "exp" => (RtOp::MathF64Exp, 0), "ln" => (RtOp::MathF64Ln, 0), "floor" => (RtOp::MathF64Floor, 0),
            "ceil" => (RtOp::MathF64Ceil, 0), "round" => (RtOp::MathF64Round, 0),
            "powf" => (RtOp::MathF64Powf, 1), "atan2" => (RtOp::MathF64Atan2, 1),
            "min" => (RtOp::MathF64Min, 1), "max" => (RtOp::MathF64Max, 1), "clamp" => (RtOp::MathF64Clamp, 2),
            _ => return None,
        })
    } else if base_ty == TypeId::F32 {
        Some(match mname {
            "sin" => (RtOp::MathF32Sin, 0), "cos" => (RtOp::MathF32Cos, 0), "tan" => (RtOp::MathF32Tan, 0),
            "exp" => (RtOp::MathF32Exp, 0), "ln" => (RtOp::MathF32Ln, 0), "floor" => (RtOp::MathF32Floor, 0),
            "ceil" => (RtOp::MathF32Ceil, 0), "round" => (RtOp::MathF32Round, 0),
            "powf" => (RtOp::MathF32Powf, 1), "atan2" => (RtOp::MathF32Atan2, 1),
            "min" => (RtOp::MathF32Min, 1), "max" => (RtOp::MathF32Max, 1), "clamp" => (RtOp::MathF32Clamp, 2),
            _ => return None,
        })
    } else {
        None
    }
}

impl<'a> FnChecker<'a> {
    pub(super) fn check_numeric_method(
        &mut self,
        eid: ExprId,
        base_ty: TypeId,
        mname: &str,
        deref_count: u8,
        method_span: Span,
        args: &[ExprId],
    ) -> Option<TypeId> {
        if let Some((op, arity)) = lookup_float_math_rt(base_ty, mname) {
            let params = vec![base_ty; arity];
            self.check_args_exact(method_span, mname, args, &params);
            let rm = ReceiverBorrow::Shared { deref_count };
            self.out.meta_mut(eid).call = Some(CallKind::Rt { op, extra_const0: None, recv_mode: rm });
            self.out.uses_rt = true;
            return Some(base_ty);
        }
        let (op, ret) = match mname {
            "to_i8" => (IntrinsicOp::ToI8, TypeId::I8),
            "to_u8" => (IntrinsicOp::ToU8, TypeId::U8),
            "to_i32" => (IntrinsicOp::ToI32, TypeId::I32),
            "to_u32" => (IntrinsicOp::ToU32, TypeId::U32),
            "to_i64" if base_ty == TypeId::F64 => (IntrinsicOp::F64ToInt, TypeId::I64),
            "to_i64" => (IntrinsicOp::ToI64, TypeId::I64),
            "to_f32" => (IntrinsicOp::ToF32, TypeId::F32),
            "to_f64" if base_ty == TypeId::I64 => (IntrinsicOp::IntToF64, TypeId::F64),
            "to_f64" => (IntrinsicOp::ToF64, TypeId::F64),
            "sqrt" if base_ty == TypeId::F64 => (IntrinsicOp::F64Sqrt, TypeId::F64),
            "sqrt" if base_ty == TypeId::F32 => (IntrinsicOp::F32Sqrt, TypeId::F32),
            "abs" if base_ty == TypeId::F64 => (IntrinsicOp::F64Abs, TypeId::F64),
            "abs" if base_ty == TypeId::F32 => (IntrinsicOp::F32Abs, TypeId::F32),
            "is_nan" if base_ty == TypeId::F64 => (IntrinsicOp::F64IsNan, TypeId::BOOL),
            "is_nan" if base_ty == TypeId::F32 => (IntrinsicOp::F32IsNan, TypeId::BOOL),
            _ => return None,
        };
        self.check_args_exact(method_span, mname, args, &[]);
        self.out.meta_mut(eid).call = Some(CallKind::Intrinsic { op, recv_mode: ReceiverBorrow::Shared { deref_count } });
        Some(ret)
    }

    pub(super) fn check_slice_method(
        &mut self,
        eid: ExprId,
        elem: TypeId,
        mutable: bool,
        mname: &str,
        deref_count: u8,
        recv_sp: Span,
        method_span: Span,
        args: &[ExprId],
    ) -> Option<TypeId> {
        let mut need_mut = false;
        let (op, params, ret): (IntrinsicOp, Vec<TypeId>, TypeId) = match mname {
            "len" => (IntrinsicOp::SliceLen, vec![], TypeId::I64),
            "is_empty" => (IntrinsicOp::SliceIsEmpty, vec![], TypeId::BOOL),
            "get" => (IntrinsicOp::SliceGet, vec![TypeId::I64], elem),
            "set" => {
                need_mut = true;
                (IntrinsicOp::SliceSet, vec![TypeId::I64, elem], TypeId::UNIT)
            }
            "subslice" => {
                let sl_ty = self.env.get_slice(elem, false).unwrap_or(TypeId::ERROR);
                (IntrinsicOp::SliceSubslice, vec![TypeId::I64, TypeId::I64], sl_ty)
            }
            _ => return None,
        };
        if need_mut && !mutable {
            self.diags.push(Diagnostic::error("E0596", recv_sp, "cannot mutate immutable `&[T]` slice"));
        }
        self.check_args_exact(method_span, mname, args, &params);
        let rm = ReceiverBorrow::Shared { deref_count };
        self.out.meta_mut(eid).call = Some(CallKind::Intrinsic { op, recv_mode: rm });
        Some(ret)
    }
}
