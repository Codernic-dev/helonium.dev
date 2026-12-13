// SPDX-License-Identifier: Apache-2.0

use std::collections::HashMap;

use crate::ast::{Ast, ExprId};
use crate::intern::{Interner, Sym};
use crate::rt::RtOp;
use crate::sema::{CheckedProgram, FuncId, Ty, TypeId};

use super::closure::lower_closure_fn;
use super::context::{is_agg, FnLower, GlobalContext, StringTable};
use super::module::IrFunc;
use super::types::{Inst, IrVal, VReg};

impl<'a> FnLower<'a> {
    pub(super) fn lower_spawn_closure(&mut self, args: &[ExprId], task_ty: TypeId) -> IrVal {
        let (fn_addr, env_ptr) = self.lower_fat_fn_pair(args[0]);
        let ret_ty = match *self.g.env.ty(task_ty) {
            Ty::Task(elem) => elem,
            _ => TypeId::UNIT,
        };
        let tramp = self.new_vreg();
        let agg_r = self.new_vreg();
        let slots_r = self.new_vreg();
        self.emit(Inst::TrampAddr { dst: tramp });
        self.emit(Inst::ConstInt { dst: agg_r, val: i64::from(is_agg(self.g.env, ret_ty)) });
        self.emit(Inst::ConstInt { dst: slots_r, val: i64::from(self.g.env.size_slots(ret_ty)) });
        self.emit_rt_call_for_ty(
            RtOp::AsyncSpawnClosure as u32,
            vec![tramp, fn_addr, env_ptr, agg_r, slots_r],
            task_ty,
        )
    }

    pub(super) fn lower_sync_closure_call(
        &mut self, op: RtOp, recv: ExprId, args: &[ExprId], ret_ty: TypeId,
    ) -> IrVal {
        let h = self.lower_derefed_handle(recv);
        if op == RtOp::HttpServerServeWorkers {
            let (w_reg, cb_idx) = if args.len() == 2 {
                let w = self.lower_expr(args[0]);
                (self.unwrap_scalar(w), 1usize)
            } else {
                let z = self.new_vreg();
                self.emit(Inst::ConstInt { dst: z, val: 0 });
                (z, 0usize)
            };
            let (fn_addr, env_ptr) = self.lower_fat_fn_pair(args[cb_idx]);
            let tramp = self.new_vreg();
            self.emit(Inst::TrampAddr { dst: tramp });
            self.emit(Inst::RtCall { op: op as u32, args: vec![h, w_reg, tramp, fn_addr, env_ptr], ret_slots: 0, dst: None });
            return IrVal::Unit;
        }
        let (fn_addr, env_ptr) = self.lower_fat_fn_pair(args[0]);
        let tramp = self.new_vreg();
        self.emit(Inst::TrampAddr { dst: tramp });
        let ret_agg = is_agg(self.g.env, ret_ty);
        let agg_r = self.new_vreg();
        let slots_r = self.new_vreg();
        self.emit(Inst::ConstInt { dst: agg_r, val: i64::from(ret_agg) });
        self.emit(Inst::ConstInt { dst: slots_r, val: i64::from(self.g.env.size_slots(ret_ty)) });
        let flat = vec![h, tramp, fn_addr, env_ptr, agg_r, slots_r];
        if ret_agg {
            self.emit(Inst::RtCall { op: op as u32, args: flat, ret_slots: 0, dst: None });
            self.stage_read_slots(ret_ty)
        } else {
            self.emit_rt_call_for_ty(op as u32, flat, ret_ty)
        }
    }

    pub(super) fn lower_path_sync_closure(&mut self, op: RtOp, args: &[ExprId], ret_ty: TypeId) -> IrVal {
        let mut flat = Vec::with_capacity(8);
        let pool_v = self.lower_expr(args[0]);
        flat.push(self.unwrap_scalar(pool_v));
        for &arg_e in &args[1..3] {
            let sv = self.lower_expr(arg_e);
            self.push_ir_val_to_rt(sv, TypeId::STR, &mut flat);
        }
        let (fn_addr, env_ptr) = self.lower_fat_fn_pair(args[3]);
        let tramp = self.new_vreg();
        self.emit(Inst::TrampAddr { dst: tramp });
        flat.push(tramp);
        flat.push(fn_addr);
        flat.push(env_ptr);
        self.emit_rt_call_for_ty(op as u32, flat, ret_ty)
    }

    fn lower_stage_option_rt(&mut self, op: RtOp, args: Vec<VReg>, ret_ty: TypeId) -> IrVal {
        let tag_r = self.new_vreg();
        self.emit(Inst::RtCall { op: op as u32, args, ret_slots: 1, dst: Some(tag_r) });
        let inner = match *self.g.env.ty(ret_ty) {
            Ty::Option(t) => t,
            _ => TypeId::I64,
        };
        self.stage_read_option_result(tag_r, inner)
    }

    fn lower_sync_new_get_set(
        &mut self, op: RtOp, opt_recv: Option<ExprId>, args: &[ExprId], ret_ty: TypeId,
    ) -> Option<IrVal> {
        match op {
            RtOp::SharedNew | RtOp::RwLockNew | RtOp::MutexNew => {
                let ty = self.g.cf.meta(args[0]).ty;
                let raw = self.lower_expr(args[0]);
                let val = self.box_service_dyn_ports(raw, ty);
                self.stage_push_val(val, ty);
                Some(self.emit_rt_call_for_ty(op as u32, vec![], ret_ty))
            }
            RtOp::SharedGet | RtOp::RwLockGet | RtOp::MutexGet | RtOp::AsyncMultiAwait => {
                let h = self.lower_derefed_handle(opt_recv?);
                self.emit(Inst::RtCall { op: op as u32, args: vec![h], ret_slots: 0, dst: None });
                Some(self.stage_read_slots(ret_ty))
            }
            RtOp::SharedSet | RtOp::RwLockSet | RtOp::MutexSet | RtOp::RwLockTryWrite | RtOp::ChanTrySendMulti => {
                let h = self.lower_derefed_handle(opt_recv?);
                let ty = self.g.cf.meta(args[0]).ty;
                let raw = self.lower_expr(args[0]);
                let val = self.box_service_dyn_ports(raw, ty);
                self.stage_push_val(val, ty);
                Some(self.emit_rt_call_for_ty(op as u32, vec![h], ret_ty))
            }
            RtOp::MutexSwap => {
                let h = self.lower_derefed_handle(opt_recv?);
                let ty = self.g.cf.meta(args[0]).ty;
                let raw = self.lower_expr(args[0]);
                let val = self.box_service_dyn_ports(raw, ty);
                self.stage_push_val(val, ty);
                self.emit(Inst::RtCall { op: op as u32, args: vec![h], ret_slots: 0, dst: None });
                Some(self.stage_read_slots(ret_ty))
            }
            _ => None,
        }
    }

    pub(super) fn lower_sync_rt_op(
        &mut self, op: RtOp, opt_recv: Option<ExprId>, args: &[ExprId], ret_ty: TypeId,
    ) -> Option<IrVal> {
        if let Some(res) = self.lower_sync_new_get_set(op, opt_recv, args, ret_ty) {
            return Some(res);
        }
        let h = self.lower_derefed_handle(opt_recv?);
        match op {
            RtOp::ChanTryRecv | RtOp::ChanRecvOpt | RtOp::RwLockTryRead | RtOp::MutexTryGet | RtOp::HttpServerTryAccept => {
                Some(self.lower_stage_option_rt(op, vec![h], ret_ty))
            }
            RtOp::ChanRecvTimeout | RtOp::HttpServerAcceptTimeout | RtOp::AsyncAwaitTimeoutMs => {
                let ms_val = self.lower_expr(args[0]);
                let ms = self.unwrap_scalar(ms_val);
                Some(self.lower_stage_option_rt(op, vec![h, ms], ret_ty))
            }
            _ => None,
        }
    }
}

pub(super) fn compute_closure_bases(ast: &Ast, checked: &CheckedProgram) -> Vec<u32> {
    let mut base = ast.funcs.len() as u32;
    (0..ast.funcs.len()).map(|i| {
        let cur = base;
        base += checked.fn_closures.get(i).map_or(0, |t| t.defs.len() as u32);
        cur
    }).collect()
}

pub(super) fn append_program_closures(
    ast: &Ast, checked: &CheckedProgram, interner: &Interner, bases: &[u32],
    strings: &mut Vec<Vec<u8>>, str_map: &mut HashMap<Sym, u32>, funcs: &mut Vec<IrFunc>,
) {
    for (i, fdecl) in ast.funcs.iter().enumerate() {
        let Some(tbl) = checked.fn_closures.get(i) else { continue; };
        for (cid, def) in tbl.defs.iter().enumerate() {
            let g_base = GlobalContext {
                fdecl, ast, env: &checked.env, interner, cf: &checked.funcs[i],
                closure_defs: &tbl.defs, closure_func_base: bases[i], active_closure: None,
            };
            let fid = FuncId(bases[i] + cid as u32);
            funcs.push(lower_closure_fn(fid, cid as u32, def, g_base, StringTable { strings, str_map }));
        }
    }
}
