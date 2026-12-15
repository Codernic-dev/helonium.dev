// SPDX-License-Identifier: Apache-2.0

use super::types_decls::SpirvBaseTypes;
use super::words::SpirvBuilder;
use crate::ir::{GpuInst, GpuKernel, GpuKernelFlavor, IrBinOp, IrFloatOp};

pub fn emit_spirv_function(b: &mut SpirvBuilder, types: &SpirvBaseTypes, fn_id: u32, k: &GpuKernel) {
    if k.flavor == GpuKernelFlavor::BitNetTernaryMatVec {
        super::ternary_emit::emit_spirv_ternary_fn(b, types, fn_id);
        return;
    }
    b.emit(54, &[types.void_ty, fn_id, 0, types.void_fn_ty]);
    let entry_lbl = b.alloc_id();
    b.emit(248, &[entry_lbl]);
    let mut vreg_ids: Vec<u32> = (0..k.vreg_count).map(|_| types.const_i64[&0]).collect();
    let label_ids: Vec<u32> = (0..k.label_count).map(|_| b.alloc_id()).collect();
    let mut terminated = false;
    for inst in &k.insts {
        emit_inst(b, types, inst, &mut vreg_ids, &label_ids, &mut terminated);
    }
    if !terminated {
        b.emit(253, &[]);
    }
    b.emit(56, &[]);
}

fn emit_inst(
    b: &mut SpirvBuilder,
    types: &SpirvBaseTypes,
    inst: &GpuInst,
    vregs: &mut [u32],
    labels: &[u32],
    terminated: &mut bool,
) {
    match inst {
        GpuInst::ConstInt { dst, val } => { vregs[dst.0 as usize] = types.const_i64[val]; }
        GpuInst::Mov { dst, src } => { vregs[dst.0 as usize] = vregs[src.0 as usize]; }
        GpuInst::IntBinOp { op, dst, lhs, rhs } => {
            let res = b.alloc_id();
            vregs[dst.0 as usize] = res;
            emit_int_binop(b, types, *op, res, vregs[lhs.0 as usize], vregs[rhs.0 as usize]);
        }
        GpuInst::FloatBinOp { op, dst, lhs, rhs } => {
            let res = b.alloc_id();
            vregs[dst.0 as usize] = res;
            emit_fp_binop(b, types, *op, res, vregs[lhs.0 as usize], vregs[rhs.0 as usize]);
        }
        GpuInst::Label(lbl) => {
            if !*terminated { b.emit(249, &[labels[lbl.0 as usize]]); }
            b.emit(248, &[labels[lbl.0 as usize]]);
            *terminated = false;
        }
        GpuInst::Jump(lbl) => { b.emit(249, &[labels[lbl.0 as usize]]); *terminated = true; }
        GpuInst::Branch { cond, then_lbl, else_lbl } => {
            b.emit(250, &[vregs[cond.0 as usize], labels[then_lbl.0 as usize], labels[else_lbl.0 as usize]]);
            *terminated = true;
        }
        GpuInst::Ret => { b.emit(253, &[]); *terminated = true; }
        _ => {}
    }
}

fn emit_int_binop(b: &mut SpirvBuilder, types: &SpirvBaseTypes, op: IrBinOp, dst: u32, lhs: u32, rhs: u32) {
    let opcode = match op {
        IrBinOp::Add => 128, IrBinOp::Sub => 130, IrBinOp::Mul => 132,
        IrBinOp::Div => 135, IrBinOp::BitAnd => 199, IrBinOp::BitOr => 197,
        IrBinOp::BitXor => 200, IrBinOp::Shl => 196, IrBinOp::Shr => 195, _ => 128,
    };
    b.emit(opcode, &[types.i64_ty, dst, lhs, rhs]);
}

fn emit_fp_binop(b: &mut SpirvBuilder, types: &SpirvBaseTypes, op: IrFloatOp, dst: u32, lhs: u32, rhs: u32) {
    let opcode = match op {
        IrFloatOp::Add => 129, IrFloatOp::Sub => 131, IrFloatOp::Mul => 133,
        IrFloatOp::Div => 136, _ => 129,
    };
    b.emit(opcode, &[types.f32_ty, dst, lhs, rhs]);
}
