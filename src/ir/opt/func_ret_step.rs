// SPDX-License-Identifier: Apache-2.0

use super::fast_hash::FastMap;

use super::cfg::{inst_def, mutates_memory};
use super::func_attrs::FuncSummaries;
use super::func_ret_domain::{is_nonneg_rt_op, CondExpr, Iv, RetState, SymInfo};
use super::func_ret_sym::{invalidate_escaped, step_sym_binop, step_sym_call};
use super::stack_alias::StackAliasInfo;
use crate::ir::{Inst, IrBinOp, IrUnOp, ScalarKind, VReg};

fn step_binop(op: IrBinOp, a: Iv, b: Iv) -> Iv {
    match op {
        IrBinOp::Add => a.add(b), IrBinOp::Sub => a.sub(b),
        IrBinOp::Mul => a.mul(b), IrBinOp::Div => a.div(b), IrBinOp::Rem => a.rem(b),
        IrBinOp::BitAnd | IrBinOp::BitOr | IrBinOp::BitXor | IrBinOp::Shl | IrBinOp::Shr => Iv { lo: i64::MIN, hi: i64::MAX },
        _ => Iv { lo: 0, hi: 1 },
    }
}

fn step_cast(st: &RetState, src: VReg, kind: ScalarKind) -> Iv {
    match kind {
        ScalarKind::U8 => st.get(src).meet(Iv { lo: 0, hi: 255 }).unwrap_or(Iv { lo: 0, hi: 255 }),
        ScalarKind::U32 => {
            let u32_iv = Iv { lo: 0, hi: u32::MAX as i64 };
            st.get(src).meet(u32_iv).unwrap_or(u32_iv)
        }
        ScalarKind::I64 => st.get(src),
        _ => Iv::TOP,
    }
}

fn record_binop_cond(
    op: IrBinOp, dst: VReg, lhs: VReg, rhs: VReg, conds: Option<&mut FastMap<VReg, CondExpr>>,
) {
    let Some(conds) = conds else { return; };
    match op {
        IrBinOp::Lt | IrBinOp::Le | IrBinOp::Gt | IrBinOp::Ge | IrBinOp::Eq | IrBinOp::Ne => {
            conds.insert(dst, CondExpr::Cmp(op, lhs, rhs));
        }
        IrBinOp::Mul if conds.contains_key(&lhs) && conds.contains_key(&rhs) => {
            conds.insert(dst, CondExpr::And(lhs, rhs));
        }
        IrBinOp::Add if conds.contains_key(&lhs) && conds.contains_key(&rhs) => {
            conds.insert(dst, CondExpr::Or(lhs, rhs));
        }
        _ => {}
    }
}

fn step_mem_inst(inst: &Inst, alias: &StackAliasInfo, st: &mut RetState) -> bool {
    match *inst {
        Inst::Load64 { dst, addr, offset } => {
            let sp = st.sym(addr).slice_ptr;
            let (iv, sym) = if offset == 8 && sp != 0 {
                (Iv::NONNEG, SymInfo { eq_slice_len: sp, ..Default::default() })
            } else if let Some(&(root, cur)) = alias.stack_regs.get(&addr) {
                let key = (root, cur as i64 + offset as i64);
                (st.slots.get(&key).copied().unwrap_or(Iv::TOP), st.slot_syms.get(&key).copied().unwrap_or_default())
            } else {
                (Iv::TOP, SymInfo::default())
            };
            st.set(dst, iv); st.set_sym(dst, sym);
            true
        }
        Inst::Store64 { src, addr, offset } => {
            if let Some(&(root, cur)) = alias.stack_regs.get(&addr) {
                let key = (root, cur as i64 + offset as i64);
                let (iv, (lt_p, lt_s), mut sym) = (st.get(src), st.eff_lt(src), st.sym(src));
                sym.lt_params = lt_p; sym.lt_slice_len = lt_s;
                if iv.is_top() { st.slots.remove(&key); } else { st.slots.insert(key, iv); }
                if sym.is_empty() { st.slot_syms.remove(&key); } else { st.slot_syms.insert(key, sym); }
            } else {
                invalidate_escaped(st, alias);
            }
            true
        }
        _ => false,
    }
}

fn step_mov_cast_unop(inst: &Inst, st: &mut RetState, conds: Option<&mut FastMap<VReg, CondExpr>>) -> bool {
    match *inst {
        Inst::ConstInt { dst, val } => { st.set(dst, Iv::exact(val)); st.set_sym(dst, SymInfo::default()); }
        Inst::Mov { dst, src } => {
            let (iv, (lt_p, lt_s), mut sym) = (st.get(src), st.eff_lt(src), st.sym(src));
            sym.lt_params = lt_p; sym.lt_slice_len = lt_s;
            st.set(dst, iv); st.set_sym(dst, sym);
            if let Some(c) = conds { if let Some(&ce) = c.get(&src) { c.insert(dst, ce); } }
        }
        Inst::IntCast { dst, src, kind } => {
            let sym = if kind == ScalarKind::I64 { st.sym(src) } else { SymInfo::default() };
            st.set(dst, step_cast(st, src, kind)); st.set_sym(dst, sym);
        }
        Inst::UnOp { op, dst, src } => {
            st.set(dst, if op == IrUnOp::Not { Iv { lo: 0, hi: 1 } } else { st.get(src).neg() });
            st.set_sym(dst, SymInfo::default());
            if op == IrUnOp::Not {
                if let Some(c) = conds {
                    if c.contains_key(&src) { c.insert(dst, CondExpr::Not(src)); }
                }
            }
        }
        _ => return false,
    }
    true
}

pub(super) fn step_inst(
    inst: &Inst, alias: &StackAliasInfo, summaries: &FuncSummaries,
    st: &mut RetState, mut conds: Option<&mut FastMap<VReg, CondExpr>>,
) {
    if let Some(d) = inst_def(inst) {
        if let Some(c) = conds.as_deref_mut() {
            if !c.is_empty() { c.retain(|&k, v| k != d && !v.uses(d)); }
        }
    }
    if step_mem_inst(inst, alias, st) || step_mov_cast_unop(inst, st, conds.as_deref_mut()) { return; }
    match *inst {
        Inst::BinOp { op, dst, lhs, rhs } => {
            let (iv, sym) = (step_binop(op, st.get(lhs), st.get(rhs)), step_sym_binop(op, st, lhs, rhs));
            st.set(dst, iv); st.set_sym(dst, sym);
            record_binop_cond(op, dst, lhs, rhs, conds);
        }
        Inst::Call { dst, func: callee, ref args } => {
            let (iv, sym) = step_sym_call(callee, args, alias, summaries, st);
            if let Some(d) = dst { st.set(d, iv); st.set_sym(d, sym); }
        }
        Inst::RtCall { op, dst, .. } => {
            if let Some(d) = dst {
                st.set(d, if is_nonneg_rt_op(op) { Iv::NONNEG } else { Iv::TOP });
                st.set_sym(d, SymInfo::default());
            }
            invalidate_escaped(st, alias);
        }
        _ => {
            if let Some(d) = inst_def(inst) { st.set(d, Iv::TOP); st.set_sym(d, SymInfo::default()); }
            if mutates_memory(inst) { invalidate_escaped(st, alias); }
        }
    }
}
