// SPDX-License-Identifier: Apache-2.0

use crate::ast::ExprId;
use crate::rt::RtOp;
use crate::span::Span;

use super::checker_core::FnChecker;
use super::scope_types::CallKind;
use super::types::TypeId;

impl<'a> FnChecker<'a> {
    pub(super) fn check_region_method(
        &mut self,
        eid: ExprId,
        is_shm: bool,
        mname: &str,
        deref_count: u8,
        behind_immut: bool,
        recv_sp: Span,
        method_span: Span,
        args: &[ExprId],
    ) -> Option<TypeId> {
        self.out.uses_rt = true;
        let u8_ro = self.env.get_slice(TypeId::U8, false).unwrap_or(TypeId::ERROR);
        let u8_rw = self.env.get_slice(TypeId::U8, true).unwrap_or(TypeId::ERROR);
        let (need, op, params, ret): (u8, RtOp, Vec<TypeId>, TypeId) = match (is_shm, mname) {
            (false, "as_slice") => (1, RtOp::SysMmapSlice, vec![], u8_ro),
            (false, "close") => (0, RtOp::SysMmapClose, vec![], TypeId::BOOL),
            (true, "as_slice") => (1, RtOp::SysShmSlice, vec![], u8_ro),
            (true, "as_mut_slice") => (2, RtOp::SysShmSlice, vec![], u8_rw),
            (true, "close") => (0, RtOp::SysShmClose, vec![TypeId::BOOL], TypeId::BOOL),
            _ => return None,
        };
        self.check_args_exact(method_span, mname, args, &params);
        let rm = self.make_recv_mode(need, deref_count, behind_immut, mname, recv_sp);
        self.out.meta_mut(eid).call = Some(CallKind::Rt { op, extra_const0: None, recv_mode: rm });
        Some(ret)
    }
}
