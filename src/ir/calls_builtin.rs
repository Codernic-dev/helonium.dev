// SPDX-License-Identifier: Apache-2.0

use crate::ast::ExprId;
use crate::rt::RtOp;
use crate::sema::{CallKind, StructId, Ty, TypeId};
use super::context::FnLower;
use super::types::{Inst, IrVal, VReg};

impl<'a> FnLower<'a> {
    fn emit_print_str(&mut self, aval: IrVal, newline: bool) {
        if let IrVal::AggPtr(sp_ptr) = aval {
            let ptr_r = self.new_vreg();
            let len_r = self.new_vreg();
            self.emit(Inst::Load64 {
                dst: ptr_r,
                addr: sp_ptr,
                offset: 0,
            });
            self.emit(Inst::Load64 {
                dst: len_r,
                addr: sp_ptr,
                offset: 8,
            });
            self.emit(Inst::PrintStr {
                ptr: ptr_r,
                len: len_r,
                newline,
            });
        }
    }

    pub(super) fn lower_call_print(&mut self, args: &[ExprId], newline: bool) -> IrVal {
        let arg_ty = self.g.cf.meta(args[0]).ty;
        let aval = self.lower_expr(args[0]);
        match *self.g.env.ty(arg_ty) {
            Ty::I8 | Ty::U8 | Ty::I32 | Ty::U32 | Ty::I64 => {
                let r = self.unwrap_scalar(aval);
                self.emit(Inst::PrintInt { val: r, newline });
            }
            Ty::Bool => {
                let r = self.unwrap_scalar(aval);
                self.emit(Inst::PrintBool { val: r, newline });
            }
            Ty::F32 => {
                let r32 = self.unwrap_scalar(aval);
                let r64 = self.new_vreg();
                self.emit(Inst::FloatCast { dst: r64, src: r32, op: super::types_compact::IrFloatCastOp::F32ToF64 });
                let sval = self.emit_rt_call_for_ty(RtOp::FloatToStr as u32, vec![r64], TypeId::STR);
                self.emit_print_str(sval, newline);
            }
            Ty::F64 => {
                let r = self.unwrap_scalar(aval);
                let sval = self.emit_rt_call_for_ty(RtOp::FloatToStr as u32, vec![r], TypeId::STR);
                self.emit_print_str(sval, newline);
            }
            Ty::Str => self.emit_print_str(aval, newline),
            _ => {}
        }
        IrVal::Unit
    }

    pub(super) fn lower_call_http_respond(
        &mut self,
        receiver: ExprId,
        args: &[ExprId],
        is_json: bool,
    ) -> IrVal {
        let (deref_cnt, base_ty) = self.unwrap_ref_layers(self.g.cf.meta(receiver).ty);
        let rval = self.lower_derefed_val(receiver, base_ty, deref_cnt);
        let mut flat = Vec::with_capacity(6);
        self.push_ir_val_to_rt(rval, base_ty, &mut flat);
        let status_val = self.lower_expr(args[0]);
        flat.push(self.unwrap_scalar(status_val));
        let ctype_str = if is_json {
            "application/json"
        } else {
            "text/plain; charset=utf-8"
        };
        let (cp, cl) = self.emit_const_str_pair(ctype_str);
        flat.push(cp);
        flat.push(cl);
        let body_val = self.lower_expr(args[1]);
        self.push_ir_val_to_rt(body_val, TypeId::STR, &mut flat);
        self.emit_rt_call_for_ty(RtOp::HttpReqRespond as u32, flat, TypeId::UNIT)
    }

    fn compute_to_json_addr(&mut self, receiver: ExprId, deref_count: u8) -> VReg {
        if deref_count == 0 {
            return self.lower_place_addr(receiver);
        }
        let first = self.lower_expr(receiver);
        let mut p = self.unwrap_scalar(first);
        for _ in 1..deref_count {
            let next = self.new_vreg();
            self.emit(Inst::Load64 {
                dst: next,
                addr: p,
                offset: 0,
            });
            p = next;
        }
        p
    }

    pub(super) fn lower_call_to_json(
        &mut self,
        receiver: ExprId,
        struct_id: StructId,
        deref_count: u8,
    ) -> IrVal {
        let base_addr = self.compute_to_json_addr(receiver, deref_count);
        let (jp, jl) = self.serialize_struct_to_json(struct_id, base_addr);
        let tmp = self.alloc_temp_slots(2);
        self.emit(Inst::Store64 {
            src: jp,
            addr: tmp,
            offset: 0,
        });
        self.emit(Inst::Store64 {
            src: jl,
            addr: tmp,
            offset: 8,
        });
        IrVal::AggPtr(tmp)
    }

    pub(super) fn lower_call_expr(&mut self, eid: ExprId, args: &[ExprId], ty: TypeId) -> IrVal {
        let Some(call_kind) = self.g.cf.meta(eid).call else {
            return IrVal::Unit;
        };
        match call_kind {
            CallKind::Print { newline } => self.lower_call_print(args, newline),
            CallKind::AssertEq => self.lower_call_assert_eq(args),
            CallKind::User(fid) => self.lower_user_call(fid, None, args),
            CallKind::ExternC { sym_name } => self.lower_extern_c(sym_name, args, ty),
            CallKind::PluginLoad { port_id } => self.lower_plugin_load(port_id, args),
            CallKind::Rt {
                op, extra_const0, ..
            } => self.lower_rt_call(op, extra_const0, None, args, ty),
            CallKind::SpawnTask { target_fn } => self.lower_spawn(target_fn, args),
            CallKind::SpawnClosure => self.lower_spawn_closure(args, ty),
            CallKind::ClosureCall { local_id } => self.lower_closure_call(local_id, args, ty),
            _ => IrVal::Unit,
        }
    }
}
