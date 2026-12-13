// SPDX-License-Identifier: Apache-2.0

use crate::ast::ExprId;
use crate::rt::RtOp;
use crate::span::Span;

use super::checker_core::FnChecker;
use super::scope_types::CallKind;
use super::types::TypeId;

impl<'a> FnChecker<'a> {
    pub(super) fn check_deming_methods(
        &mut self,
        eid: ExprId,
        base_ty: TypeId,
        mname: &str,
        deref_count: u8,
        behind_immut: bool,
        recv_sp: Span,
        method_span: Span,
        args: &[ExprId],
    ) -> Option<TypeId> {
        if base_ty == TypeId::TENSOR {
            return self.check_tensor_method(eid, mname, deref_count, behind_immut, recv_sp, method_span, args);
        }
        if base_ty == TypeId::TAPE {
            return self.check_tape_method(eid, mname, deref_count, behind_immut, recv_sp, method_span, args);
        }
        if base_ty == TypeId::PDCA_TRAINER {
            return self.check_pdca_method(eid, mname, deref_count, behind_immut, recv_sp, method_span, args);
        }
        None
    }

    fn check_tensor_method(
        &mut self,
        eid: ExprId,
        mname: &str,
        deref_count: u8,
        behind_immut: bool,
        recv_sp: Span,
        method_span: Span,
        args: &[ExprId],
    ) -> Option<TypeId> {
        self.out.uses_rt = true;
        let t_ref = self.env.get_ref(TypeId::TENSOR, false).unwrap_or(TypeId::TENSOR);
        let bytes_ref = self.env.get_ref(TypeId::BYTES, false).unwrap_or(TypeId::BYTES);
        let (op, params, ret, is_mut) = match mname {
            "rows" => (RtOp::TensorRows, vec![], TypeId::I64, false),
            "cols" => (RtOp::TensorCols, vec![], TypeId::I64, false),
            "get" => (RtOp::TensorGet, vec![TypeId::I64, TypeId::I64], TypeId::F64, false),
            "set" => (RtOp::TensorSet, vec![TypeId::I64, TypeId::I64, TypeId::F64], TypeId::UNIT, true),
            "add" => (RtOp::TensorAdd, vec![t_ref], TypeId::TENSOR, false),
            "matmul" => (RtOp::TensorMatmul, vec![t_ref], TypeId::TENSOR, false),
            "relu" => (RtOp::TensorRelu, vec![], TypeId::TENSOR, false),
            "mse_loss" => (RtOp::TensorMseLoss, vec![t_ref], TypeId::F64, false),
            "quantize_i8" => (RtOp::TensorQuantizeI8, vec![], TypeId::BYTES, false),
            "dequantize_i8" => (RtOp::TensorDequantizeI8, vec![bytes_ref, TypeId::I64, TypeId::I64, TypeId::F64], TypeId::TENSOR, false),
            "clone_tensor" => (RtOp::TensorClone, vec![], TypeId::TENSOR, false),
            _ => return None,
        };
        self.check_args_exact(method_span, mname, args, &params);
        let immut_flag = if is_mut { behind_immut } else { false };
        let rm = self.make_recv_mode(1, deref_count, immut_flag, mname, recv_sp);
        self.out.meta_mut(eid).call = Some(CallKind::Rt { op, extra_const0: None, recv_mode: rm });
        Some(ret)
    }

    fn check_tape_method(
        &mut self,
        eid: ExprId,
        mname: &str,
        deref_count: u8,
        behind_immut: bool,
        recv_sp: Span,
        method_span: Span,
        args: &[ExprId],
    ) -> Option<TypeId> {
        self.out.uses_rt = true;
        let t_ref = self.env.get_ref(TypeId::TENSOR, false).unwrap_or(TypeId::TENSOR);
        let (op, params, ret) = match mname {
            "var" => (RtOp::TapeVar, vec![t_ref], TypeId::I64),
            "const_tensor" => (RtOp::TapeConst, vec![t_ref], TypeId::I64),
            "matmul" => (RtOp::TapeMatmul, vec![TypeId::I64, TypeId::I64], TypeId::I64),
            "add" => (RtOp::TapeAdd, vec![TypeId::I64, TypeId::I64], TypeId::I64),
            "relu" => (RtOp::TapeRelu, vec![TypeId::I64], TypeId::I64),
            "mse" => (RtOp::TapeMse, vec![TypeId::I64, TypeId::I64], TypeId::I64),
            "backward" => (RtOp::TapeBackward, vec![TypeId::I64], TypeId::F64),
            "grad" => (RtOp::TapeGrad, vec![TypeId::I64], TypeId::TENSOR),
            "clear" => (RtOp::TapeClear, vec![], TypeId::UNIT),
            _ => return None,
        };
        self.check_args_exact(method_span, mname, args, &params);
        let rm = self.make_recv_mode(1, deref_count, behind_immut, mname, recv_sp);
        self.out.meta_mut(eid).call = Some(CallKind::Rt { op, extra_const0: None, recv_mode: rm });
        Some(ret)
    }

    fn check_pdca_method(
        &mut self,
        eid: ExprId,
        mname: &str,
        deref_count: u8,
        behind_immut: bool,
        recv_sp: Span,
        method_span: Span,
        args: &[ExprId],
    ) -> Option<TypeId> {
        self.out.uses_rt = true;
        let t_ref = self.env.get_ref(TypeId::TENSOR, false).unwrap_or(TypeId::TENSOR);
        let t_mut = self.env.get_ref(TypeId::TENSOR, true).unwrap_or(TypeId::TENSOR);
        let (op, params, ret, is_mut) = match mname {
            "plan_snapshot" => (RtOp::PdcaPlanSnapshot, vec![t_ref], TypeId::UNIT, true),
            "check_and_act" => (RtOp::PdcaCheckAndAct, vec![t_mut, TypeId::F64], TypeId::BOOL, true),
            "best_loss" => (RtOp::PdcaBestLoss, vec![], TypeId::F64, false),
            "rollbacks" => (RtOp::PdcaRollbacks, vec![], TypeId::I64, false),
            _ => return None,
        };
        self.check_args_exact(method_span, mname, args, &params);
        let immut_flag = if is_mut { behind_immut } else { false };
        let rm = self.make_recv_mode(1, deref_count, immut_flag, mname, recv_sp);
        self.out.meta_mut(eid).call = Some(CallKind::Rt { op, extra_const0: None, recv_mode: rm });
        Some(ret)
    }
}
