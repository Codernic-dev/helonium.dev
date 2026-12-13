// SPDX-License-Identifier: Apache-2.0

use std::collections::HashMap;
use crate::ast::{Ast, Block, ExprId, FnDecl};
use crate::intern::{Interner, Sym};
use crate::sema::{CheckedFn, CheckedProgram, FuncSig, GlobalEnv, LocalId, Ty, TypeId};
use super::context::{is_agg, FnLower, FnLowerState, GlobalContext, StringTable};
use super::module::{build_extern_c_func, IrFunc, IrModule, IrParamKind};
use super::types::{Inst, VReg};

pub(super) fn compute_local_offsets(cf: &CheckedFn, env: &GlobalEnv) -> (Vec<u32>, u32) {
    let mut local_offsets = Vec::with_capacity(cf.locals.len());
    let mut stack_bytes = 0u32;
    for loc in &cf.locals {
        local_offsets.push(stack_bytes);
        let slots = env.size_slots(loc.ty).max(1);
        stack_bytes += slots * 8;
    }
    (local_offsets, stack_bytes)
}

fn setup_params(sig: &FuncSig, has_sret: bool) -> (Option<VReg>, Vec<VReg>, u32) {
    let mut next_vreg = 0u32;
    let sret_vreg = if has_sret {
        let r = VReg(next_vreg);
        next_vreg += 1;
        Some(r)
    } else {
        None
    };
    let mut param_vregs = Vec::with_capacity(sig.params.len());
    for _ in &sig.params {
        param_vregs.push(VReg(next_vreg));
        next_vreg += 1;
    }
    (sret_vreg, param_vregs, next_vreg)
}

fn spill_incoming_params(
    ctx: &mut FnLower,
    sig: &FuncSig,
    param_vregs: &[VReg],
    env: &GlobalEnv,
) {
    for (i, &(_, pty, _)) in sig.params.iter().enumerate() {
        let lid = LocalId(i as u32);
        let dst_addr = ctx.new_vreg();
        let off = ctx.state.local_offsets[lid.0 as usize];
        ctx.emit(Inst::StackAddr {
            dst: dst_addr,
            byte_offset: off,
        });
        let incoming = param_vregs[i];
        if is_agg(env, pty) {
            let slots = env.size_slots(pty);
            ctx.copy_slots(dst_addr, 0, incoming, 0, slots);
        } else {
            ctx.emit(Inst::Store64 {
                src: incoming,
                addr: dst_addr,
                offset: 0,
            });
        }
    }
}

fn emit_fn_body(ctx: &mut FnLower, req_e: Option<ExprId>, sig_name: &str, body: &Block) {
    if !ctx.g.cf.elide_requires {
        if let Some(req) = req_e {
            let msg = format!(
                "contract violation: precondition (requires) failed in `{}`\n",
                sig_name
            );
            ctx.emit_contract_check(req, &msg, 102);
        }
    }
    ctx.state.escaped_syms = super::scope_drop::collect_escaped_syms(body, ctx.g.ast, ctx.g.env, ctx.g.cf);
    let body_val = ctx.lower_block(body);
    ctx.emit_return_val(body_val);
}

fn build_fn_state(
    sig: &FuncSig,
    local_offsets: Vec<u32>,
    stack_bytes: u32,
    sret_vreg: Option<VReg>,
    total_ir_params: u32,
) -> FnLowerState {
    FnLowerState {
        next_vreg: total_ir_params,
        next_lbl: 0,
        stack_bytes,
        local_offsets,
        sret_vreg,
        ret_ty: sig.ret_ty,
        loop_stack: Vec::new(),
        scope_drops: Vec::new(),
        stmt_temps: Vec::new(),
        escaped_syms: std::collections::HashSet::new(),
        insts: Vec::with_capacity(64),
    }
}

pub(super) fn param_kind_of(env: &GlobalEnv, ty: TypeId) -> IrParamKind {
    match env.ty(ty) {
        Ty::Slice { elem, .. } => match *elem {
            TypeId::I8 => IrParamKind::SliceI8,
            TypeId::I32 | TypeId::U32 => IrParamKind::SliceI32,
            TypeId::F32 => IrParamKind::SliceF32,
            _ => IrParamKind::SliceU8,
        },
        Ty::I32 | Ty::U32 => IrParamKind::I32,
        Ty::F32 => IrParamKind::F32,
        Ty::F64 => IrParamKind::F64,
        Ty::Ref { .. } => IrParamKind::Ptr,
        _ => IrParamKind::I64,
    }
}

pub(super) fn lower_fn(
    fdecl: &FnDecl, cf: &CheckedFn, ast: &Ast, env: &GlobalEnv, interner: &Interner,
    cdefs: (&[crate::sema::ClosureDef], u32),
    strings: &mut Vec<Vec<u8>>, str_map: &mut HashMap<Sym, u32>,
) -> IrFunc {
    let sig = &env.funcs[cf.func_id.0 as usize];
    let (local_offsets, stack_bytes) = compute_local_offsets(cf, env);
    let has_sret = is_agg(env, sig.ret_ty);
    let (sret_vreg, param_vregs, total_ir_params) = setup_params(sig, has_sret);
    let param_kinds = sig.params.iter().map(|p| param_kind_of(env, p.1)).collect();
    let state = build_fn_state(sig, local_offsets, stack_bytes, sret_vreg, total_ir_params);

    let mut ctx = FnLower {
        g: GlobalContext {
            fdecl, ast, env, interner, cf, closure_defs: cdefs.0, closure_func_base: cdefs.1, active_closure: None,
        },
        s: StringTable { strings, str_map },
        state,
    };

    spill_incoming_params(&mut ctx, sig, &param_vregs, env);
    emit_fn_body(&mut ctx, fdecl.requires, &sig.ir_name, &fdecl.body);

    IrFunc {
        id: cf.func_id,
        name: sig.ir_name.clone(),
        is_main: sig.impl_owner.is_none() && sig.name == interner.kw.fn_main,
        param_count: total_ir_params,
        param_kinds,
        vreg_count: ctx.state.next_vreg,
        label_count: ctx.state.next_lbl,
        local_stack_bytes: ctx.state.stack_bytes,
        src_file: String::new(),
        src_line: 1,
        insts: ctx.state.insts,
    }
}

pub fn lower_program(ast: &Ast, checked: &CheckedProgram, interner: &Interner) -> IrModule {
    let mut strings: Vec<Vec<u8>> = Vec::new();
    let mut str_map: HashMap<Sym, u32> = HashMap::new();
    strings.push(b"assertion failed: left != right\n".to_vec());
    let bases = super::closure_sync::compute_closure_bases(ast, checked);
    let mut funcs = Vec::with_capacity(ast.funcs.len());
    for (i, fdecl) in ast.funcs.iter().enumerate() {
        let cf = &checked.funcs[i];
        if fdecl.is_extern_c {
            funcs.push(build_extern_c_func(fdecl, cf, interner));
        } else {
            let defs = checked.fn_closures.get(i).map_or(&[][..], |t| &t.defs);
            funcs.push(lower_fn(fdecl, cf, ast, &checked.env, interner, (defs, bases[i]), &mut strings, &mut str_map));
        }
    }
    super::closure_sync::append_program_closures(ast, checked, interner, &bases, &mut strings, &mut str_map, &mut funcs);
    let main_func = checked.env.func_by_name.get(&interner.kw.fn_main).copied();
    IrModule { funcs, main_func, strings, uses_rt: checked.uses_rt }
}

pub fn populate_ir_debug_locs(ir: &mut IrModule, ast: &Ast, sm: &crate::span::SourceMap) {
    for (ir_fn, fdecl) in ir.funcs.iter_mut().zip(ast.funcs.iter()) {
        if let Some(mf) = sm.file_for_pos(fdecl.span.start) {
            let local_start = fdecl.span.start.saturating_sub(mf.base_offset);
            let (line, _, _) = mf.sf.line_col(local_start);
            ir_fn.src_file = mf.sf.name.clone();
            ir_fn.src_line = line as u32;
        }
    }
}
