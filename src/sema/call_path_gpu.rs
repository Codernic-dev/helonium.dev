// SPDX-License-Identifier: Apache-2.0

use crate::ast::ExprId;
use crate::intern::Sym;
use crate::rt::RtOp;
use crate::span::{Diagnostic, Span};

use super::checker_core::FnChecker;
use super::scope_types::{CallKind, ReceiverBorrow};
use super::types::TypeId;

impl<'a> FnChecker<'a> {
    fn gpu_call_spec(&self, mname: &str) -> Option<(RtOp, Vec<TypeId>, TypeId)> {
        let s_u8 = self.env.get_slice(TypeId::U8, false).unwrap_or(TypeId::ERROR);
        let s_i8 = self.env.get_slice(TypeId::I8, false).unwrap_or(TypeId::ERROR);
        let s_i32_mut = self.env.get_slice(TypeId::I32, true).unwrap_or(TypeId::ERROR);
        Some(match mname {
            "backend_name" => (RtOp::GpuBackendName, vec![], TypeId::STR),
            "device_count" => (RtOp::GpuDeviceCount, vec![], TypeId::I64),
            "device_info_json" => (RtOp::GpuDeviceInfoJson, vec![], TypeId::STR),
            "cpu_isa" => (RtOp::GpuCpuIsa, vec![], TypeId::STR),
            "ternary_matvec" => (
                RtOp::GpuTernaryMatVec,
                vec![s_u8, s_i8, s_i32_mut, TypeId::I64, TypeId::I64],
                TypeId::UNIT,
            ),
            _ => return None,
        })
    }

    pub(super) fn check_gpu_path_calls(
        &mut self,
        eid: ExprId,
        ns: Sym,
        sp: Span,
        mname: &str,
        args: &[ExprId],
    ) -> Option<TypeId> {
        if self.interner.resolve(ns) != "gpu" {
            return None;
        }
        let Some((op, params, ret)) = self.gpu_call_spec(mname) else {
            self.diags.push(Diagnostic::error("E0425", sp, format!("unknown `gpu::` function `{mname}`")));
            return Some(TypeId::ERROR);
        };
        self.check_args_exact(sp, mname, args, &params);
        self.out.meta_mut(eid).call = Some(CallKind::Rt {
            op,
            extra_const0: None,
            recv_mode: ReceiverBorrow::None,
        });
        Some(ret)
    }
}
