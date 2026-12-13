// SPDX-License-Identifier: Apache-2.0

use std::collections::{HashMap, HashSet};

use crate::ast::ExprId;
use crate::rt::RtOp;
use crate::sema::{ClosureDef, FuncId, LocalId, TypeId};

use super::context::{is_agg, ActiveIrClosure, FnLower, FnLowerState, GlobalContext, StringTable};
use super::lower_fn::{compute_local_offsets, param_kind_of};
use super::module::{IrFunc, IrParamKind};
use super::types::{Inst, IrBinOp, IrVal, VReg};

impl<'a> FnLower<'a> {
    pub(super) fn addr_for_local(&mut self, lid: LocalId) -> VReg {
        if let Some(ac) = &self.g.active_closure {
            if let Some(&(slot_off, by_ref)) = ac.capture_map.get(&lid) {
                let base = ac.env_vreg;
                if by_ref {
                    let ptr = self.new_vreg();
                    self.emit(Inst::Load64 { dst: ptr, addr: base, offset: (slot_off * 8) as i32 });
                    return ptr;
                }
                if slot_off == 0 { return base; }
                let off = self.new_vreg();
                self.emit(Inst::ConstInt { dst: off, val: (slot_off * 8) as i64 });
                let dst = self.new_vreg();
                self.emit(Inst::BinOp { op: IrBinOp::Add, dst, lhs: base, rhs: off });
                return dst;
            }
        }
        let r = self.new_vreg();
        self.emit(Inst::StackAddr { dst: r, byte_offset: self.state.local_offsets[lid.0 as usize] });
        r
    }

    fn emit_closure_env_alloc(&mut self, def: &ClosureDef) -> VReg {
        if def.total_capture_slots == 0 {
            let z = self.new_vreg();
            self.emit(Inst::ConstInt { dst: z, val: 0 });
            return z;
        }
        self.emit(Inst::RtCall { op: RtOp::StageClear as u32, args: vec![], ret_slots: 0, dst: None });
        for cap in &def.captures {
            let addr = self.addr_for_local(cap.outer_local);
            if cap.by_ref {
                self.emit(Inst::RtCall { op: RtOp::StagePushSlot as u32, args: vec![addr], ret_slots: 0, dst: None });
            } else {
                let slots = self.g.env.size_slots(cap.ty).max(1);
                for s in 0..slots {
                    let v = self.new_vreg();
                    self.emit(Inst::Load64 { dst: v, addr, offset: (s * 8) as i32 });
                    self.emit(Inst::RtCall { op: RtOp::StagePushSlot as u32, args: vec![v], ret_slots: 0, dst: None });
                }
            }
        }
        let env = self.new_vreg();
        self.emit(Inst::RtCall { op: RtOp::ClosureAllocEnv as u32, args: vec![], ret_slots: 1, dst: Some(env) });
        env
    }

    pub(super) fn lower_closure_init(&mut self, eid: ExprId) -> IrVal {
        let cid = self.g.cf.meta(eid).closure_id.unwrap_or(0);
        let def = self.g.closure_defs[cid as usize].clone();
        let env_ptr = self.emit_closure_env_alloc(&def);
        let fn_reg = self.new_vreg();
        self.emit(Inst::LoadFuncAddr { dst: fn_reg, func: FuncId(self.g.closure_func_base + cid) });
        let fat = self.alloc_temp_slots(2);
        self.emit(Inst::Store64 { src: fn_reg, addr: fat, offset: 0 });
        self.emit(Inst::Store64 { src: env_ptr, addr: fat, offset: 8 });
        IrVal::AggPtr(fat)
    }

    pub(super) fn lower_fat_fn_pair(&mut self, expr: ExprId) -> (VReg, VReg) {
        let fval = self.lower_expr(expr);
        let fat_ptr = self.unwrap_ptr_or_scalar(fval);
        let fn_addr = self.new_vreg();
        let env_ptr = self.new_vreg();
        self.emit(Inst::Load64 { dst: fn_addr, addr: fat_ptr, offset: 0 });
        self.emit(Inst::Load64 { dst: env_ptr, addr: fat_ptr, offset: 8 });
        (fn_addr, env_ptr)
    }

    fn push_indirect_args(&mut self, args: &[ExprId], ir_args: &mut Vec<VReg>) {
        for &arg_e in args {
            let arg_ty = self.g.cf.meta(arg_e).ty;
            let aval = self.lower_expr(arg_e);
            if is_agg(self.g.env, arg_ty) {
                let pslots = self.g.env.size_slots(arg_ty);
                let tmp = self.alloc_temp_slots(pslots);
                let src_p = self.unwrap_ptr_or_scalar(aval);
                self.copy_slots(tmp, 0, src_p, 0, pslots);
                ir_args.push(tmp);
            } else {
                ir_args.push(self.unwrap_scalar(aval));
            }
        }
    }

    pub(super) fn lower_closure_call(&mut self, local_id: LocalId, args: &[ExprId], ret_ty: TypeId) -> IrVal {
        let fat_addr = self.addr_for_local(local_id);
        let fn_ptr = self.new_vreg();
        let env_ptr = self.new_vreg();
        self.emit(Inst::Load64 { dst: fn_ptr, addr: fat_addr, offset: 0 });
        self.emit(Inst::Load64 { dst: env_ptr, addr: fat_addr, offset: 8 });
        let mut ir_args = Vec::with_capacity(args.len() + 2);
        let sret_slot = if is_agg(self.g.env, ret_ty) {
            let s = self.alloc_temp_slots(self.g.env.size_slots(ret_ty));
            ir_args.push(s);
            Some(s)
        } else { None };
        ir_args.push(env_ptr);
        self.push_indirect_args(args, &mut ir_args);
        if let Some(s) = sret_slot {
            self.emit(Inst::CallIndirect { dst: None, fn_ptr, args: ir_args });
            IrVal::AggPtr(s)
        } else if ret_ty == TypeId::UNIT || ret_ty == TypeId::NEVER {
            self.emit(Inst::CallIndirect { dst: None, fn_ptr, args: ir_args });
            IrVal::Unit
        } else {
            let dst = self.new_vreg();
            self.emit(Inst::CallIndirect { dst: Some(dst), fn_ptr, args: ir_args });
            IrVal::Scalar(dst)
        }
    }
}

struct ClosureParamLayout {
    sret: Option<VReg>,
    env_vreg: VReg,
    params: Vec<(LocalId, VReg)>,
    kinds: Vec<IrParamKind>,
    total: u32,
}

fn build_closure_params(def: &ClosureDef, env: &crate::sema::GlobalEnv) -> ClosureParamLayout {
    let mut next_vreg = 0u32;
    let sret = if is_agg(env, def.ret_ty) { next_vreg += 1; Some(VReg(0)) } else { None };
    let env_vreg = VReg(next_vreg);
    next_vreg += 1;
    let mut params = Vec::with_capacity(def.param_locals.len());
    let mut kinds = Vec::with_capacity(1 + def.param_locals.len());
    kinds.push(IrParamKind::Ptr);
    for (i, &lid) in def.param_locals.iter().enumerate() {
        params.push((lid, VReg(next_vreg)));
        next_vreg += 1;
        kinds.push(param_kind_of(env, def.param_tys[i]));
    }
    ClosureParamLayout { sret, env_vreg, params, kinds, total: next_vreg }
}

fn spill_closure_params(ctx: &mut FnLower, params: &[(LocalId, VReg)]) {
    for &(lid, pv) in params {
        let pty = ctx.g.cf.locals[lid.0 as usize].ty;
        let dst_addr = ctx.new_vreg();
        ctx.emit(Inst::StackAddr { dst: dst_addr, byte_offset: ctx.state.local_offsets[lid.0 as usize] });
        if is_agg(ctx.g.env, pty) {
            let slots = ctx.g.env.size_slots(pty);
            ctx.copy_slots(dst_addr, 0, pv, 0, slots);
        } else {
            ctx.emit(Inst::Store64 { src: pv, addr: dst_addr, offset: 0 });
        }
    }
}

pub(super) fn lower_closure_fn(
    fid: FuncId, cid: u32, def: &ClosureDef, g_base: GlobalContext<'_>, s: StringTable<'_>,
) -> IrFunc {
    let (local_offsets, stack_bytes) = compute_local_offsets(g_base.cf, g_base.env);
    let layout = build_closure_params(def, g_base.env);
    let mut capture_map = HashMap::with_capacity(def.captures.len());
    for cap in &def.captures {
        capture_map.insert(cap.outer_local, (cap.slot_offset, cap.by_ref));
    }
    let state = FnLowerState {
        next_vreg: layout.total, next_lbl: 0, stack_bytes, local_offsets, sret_vreg: layout.sret,
        ret_ty: def.ret_ty, loop_stack: Vec::new(), scope_drops: Vec::new(), stmt_temps: Vec::new(),
        escaped_syms: HashSet::new(), insts: Vec::with_capacity(32),
    };
    let g = GlobalContext { active_closure: Some(ActiveIrClosure { env_vreg: layout.env_vreg, capture_map }), ..g_base };
    let mut ctx = FnLower { g, s, state };
    spill_closure_params(&mut ctx, &layout.params);
    ctx.state.escaped_syms = super::scope_drop::collect_escaped_syms(&def.body, ctx.g.ast, ctx.g.env, ctx.g.cf);
    let body_val = ctx.lower_block(&def.body);
    ctx.emit_return_val(body_val);
    IrFunc {
        id: fid, name: format!("__closure_{}_{}", g_base.cf.func_id.0, cid), is_main: false,
        param_count: layout.total, param_kinds: layout.kinds, vreg_count: ctx.state.next_vreg,
        label_count: ctx.state.next_lbl, local_stack_bytes: ctx.state.stack_bytes,
        src_file: String::new(), src_line: 1, insts: ctx.state.insts,
    }
}
