// SPDX-License-Identifier: Apache-2.0

use crate::ast::{Expr, ExprId};
use crate::rt::RtOp;
use crate::sema::{CallKind, CheckedFn, GlobalEnv, Ty, TypeId};
use super::context::FnLower;
use super::types::{Inst, IrVal, VReg};

pub(super) fn drop_op_for_ty(env: &GlobalEnv, ty: TypeId) -> Option<RtOp> {
    match env.ty(ty) {
        Ty::Vec(_) => Some(RtOp::VecMultiFree),
        Ty::Map { .. } => Some(RtOp::MapFree),
        Ty::Set(_) => Some(RtOp::SetFree),
        Ty::Bytes => Some(RtOp::BytesFree),
        Ty::Tensor => Some(RtOp::DemingTensorFree),
        _ => None,
    }
}

pub(super) fn has_droppables(env: &GlobalEnv, ty: TypeId) -> bool {
    if drop_op_for_ty(env, ty).is_some() {
        return true;
    }
    if let Ty::Struct(sid) = env.ty(ty) {
        return env.structs[sid.0 as usize]
            .fields
            .iter()
            .any(|f| has_droppables(env, f.ty));
    }
    false
}

fn is_fresh_alloc_rt(op: RtOp) -> bool {
    matches!(
        op,
        RtOp::VecNew | RtOp::VecMultiNew | RtOp::MapNew | RtOp::SetNew | RtOp::MapKeys
            | RtOp::BytesNew | RtOp::BytesWithCap | RtOp::BytesFromStr
            | RtOp::BytesFromHex | RtOp::BytesSlice | RtOp::BytesClone | RtOp::FsReadBytes
            | RtOp::DemingZeros | RtOp::DemingOnes | RtOp::DemingFromVec
            | RtOp::DemingRandn | RtOp::TensorAdd | RtOp::TensorMatmul
            | RtOp::TensorRelu | RtOp::TensorClone
            | RtOp::TensorQuantizeI8 | RtOp::TensorDequantizeI8
    )
}

pub(super) fn is_fresh_owned_rvalue(
    ast: &crate::ast::Ast,
    cf: &CheckedFn,
    env: &GlobalEnv,
    eid: ExprId,
) -> bool {
    let ty = cf.meta(eid).ty;
    if matches!(env.ty(ty), Ty::Ref { .. }) || !has_droppables(env, ty) {
        return false;
    }
    match ast.expr(eid) {
        Expr::Call { .. } | Expr::PathCall { .. } | Expr::MethodCall { .. } => {
            if cf.meta(eid).field.is_some() {
                return false;
            }
            match cf.meta(eid).call {
                Some(CallKind::User(_))
                | Some(CallKind::UserMethod { .. })
                | Some(CallKind::Simd(_)) => true,
                Some(CallKind::Rt { op, .. }) => is_fresh_alloc_rt(op),
                _ => false,
            }
        }
        Expr::StructInit { .. } => true,
        _ => false,
    }
}

impl<'a> FnLower<'a> {
    pub(super) fn track_rvalue_addr_drop(&mut self, eid: ExprId, addr: VReg) {
        if is_fresh_owned_rvalue(self.g.ast, self.g.cf, self.g.env, eid) {
            let ty = self.g.cf.meta(eid).ty;
            self.state.stmt_temps.push((addr, ty));
        }
    }

    pub(super) fn track_rvalue_val_drop(&mut self, eid: ExprId, val: IrVal) {
        if !is_fresh_owned_rvalue(self.g.ast, self.g.cf, self.g.env, eid) {
            return;
        }
        let ty = self.g.cf.meta(eid).ty;
        let addr = match val {
            IrVal::AggPtr(p) => p,
            IrVal::Scalar(s) => {
                let tmp = self.alloc_temp_slots(1);
                self.emit(Inst::Store64 { src: s, addr: tmp, offset: 0 });
                tmp
            }
            IrVal::Unit => return,
        };
        self.state.stmt_temps.push((addr, ty));
    }

    pub(super) fn flush_stmt_temps(&mut self) {
        let temps = std::mem::take(&mut self.state.stmt_temps);
        for (addr, ty) in temps.into_iter().rev() {
            self.emit_drops_at_addr(addr, ty);
        }
    }

    pub(super) fn push_temp_scope(&mut self) -> Vec<(VReg, TypeId)> {
        std::mem::take(&mut self.state.stmt_temps)
    }

    pub(super) fn pop_temp_scope(&mut self, saved: Vec<(VReg, TypeId)>) {
        self.flush_stmt_temps();
        self.state.stmt_temps = saved;
    }
}
