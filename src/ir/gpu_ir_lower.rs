// SPDX-License-Identifier: Apache-2.0

use super::gpu_ir::{
    GpuBinding, GpuBindingKind, GpuInst, GpuIrModule, GpuKernel, GpuKernelFlavor, GpuMathIntrinsic,
};
use super::{Inst, IrFunc, IrModule, IrSimdOp, ScalarKind};

fn build_bindings(func: &IrFunc) -> Vec<GpuBinding> {
    if func.param_kinds.is_empty() {
        return (0..func.param_count as usize)
            .map(|i| GpuBinding { index: i, kind: GpuBindingKind::SliceF32 })
            .collect();
    }
    func.param_kinds
        .iter()
        .enumerate()
        .map(|(i, &k)| GpuBinding { index: i, kind: GpuBindingKind::from_ir_param(k) })
        .collect()
}

fn infer_fp_vregs(func: &IrFunc) -> Vec<bool> {
    let mut is_fp = vec![false; func.vreg_count as usize + 1];
    for inst in &func.insts {
        match inst {
            Inst::FloatBinOp { dst, .. }
            | Inst::Float32BinOp { dst, .. }
            | Inst::FloatUnOp { dst, .. }
            | Inst::FloatCast { dst, .. } => {
                if let Some(slot) = is_fp.get_mut(dst.0 as usize) {
                    *slot = true;
                }
            }
            Inst::LoadElem { dst, kind: ScalarKind::F32 | ScalarKind::F64, .. } => {
                if let Some(slot) = is_fp.get_mut(dst.0 as usize) {
                    *slot = true;
                }
            }
            Inst::RtCall { op, dst: Some(d), .. } if GpuMathIntrinsic::from_rt_op(*op).is_some() => {
                if let Some(slot) = is_fp.get_mut(d.0 as usize) {
                    *slot = true;
                }
            }
            _ => {}
        }
    }
    is_fp
}

fn lower_gpu_inst(inst: &Inst) -> Option<GpuInst> {
    match inst {
        Inst::ConstInt { dst, val } => Some(GpuInst::ConstInt { dst: *dst, val: *val }),
        Inst::Mov { dst, src } => Some(GpuInst::Mov { dst: *dst, src: *src }),
        Inst::BinOp { op, dst, lhs, rhs } => Some(GpuInst::IntBinOp { op: *op, dst: *dst, lhs: *lhs, rhs: *rhs }),
        Inst::UnOp { op, dst, src } => Some(GpuInst::IntUnOp { op: *op, dst: *dst, src: *src }),
        Inst::FloatBinOp { op, dst, lhs, rhs } | Inst::Float32BinOp { op, dst, lhs, rhs } => {
            Some(GpuInst::FloatBinOp { op: *op, dst: *dst, lhs: *lhs, rhs: *rhs })
        }
        Inst::FloatUnOp { op, dst, src } => Some(GpuInst::FloatUnOp { op: *op, dst: *dst, src: *src }),
        Inst::FloatCast { dst, src, op } => Some(GpuInst::FloatCast { dst: *dst, src: *src, op: *op }),
        Inst::IntCast { dst, src, kind } => Some(GpuInst::IntCast { dst: *dst, src: *src, kind: *kind }),
        Inst::LoadElem { dst, ptr, idx, kind } => {
            Some(GpuInst::LoadElem { dst: *dst, ptr: *ptr, idx: *idx, kind: *kind })
        }
        Inst::StoreElem { ptr, idx, val, kind } => {
            Some(GpuInst::StoreElem { ptr: *ptr, idx: *idx, val: *val, kind: *kind })
        }
        Inst::RtCall { op, args, dst: Some(d), .. } => GpuMathIntrinsic::from_rt_op(*op)
            .map(|intrinsic| GpuInst::MathCall { dst: *d, intrinsic, args: args.clone() }),
        Inst::Label(l) => Some(GpuInst::Label(*l)),
        Inst::Jump(l) => Some(GpuInst::Jump(*l)),
        Inst::Branch { cond, then_lbl, else_lbl } => {
            Some(GpuInst::Branch { cond: *cond, then_lbl: *then_lbl, else_lbl: *else_lbl })
        }
        Inst::Ret { .. } => Some(GpuInst::Ret),
        _ => None,
    }
}

fn lower_kernel(func: &IrFunc) -> GpuKernel {
    let is_ternary = func
        .insts
        .iter()
        .any(|i| matches!(i, Inst::SimdOp { op: IrSimdOp::TernaryMatVec, .. }));
    let flavor = if is_ternary {
        GpuKernelFlavor::BitNetTernaryMatVec
    } else {
        GpuKernelFlavor::GenericSimt
    };
    let insts = if is_ternary {
        Vec::new()
    } else {
        func.insts.iter().filter_map(lower_gpu_inst).collect()
    };
    GpuKernel {
        name: func.name.clone(),
        flavor,
        bindings: build_bindings(func),
        vreg_count: func.vreg_count,
        label_count: func.label_count,
        is_fp: infer_fp_vregs(func),
        insts,
    }
}

pub fn lower_to_gpu_ir(ir: &IrModule) -> Result<GpuIrModule, String> {
    let kernels = ir.funcs.iter().map(lower_kernel).collect();
    Ok(GpuIrModule { kernels })
}
