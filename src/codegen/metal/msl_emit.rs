// SPDX-License-Identifier: Apache-2.0

use std::fmt::Write;
use crate::ir::{
    GpuBindingKind, GpuInst, GpuKernel, GpuMathIntrinsic, IrBinOp, IrFloatOp, IrUnOp, ScalarKind,
    VReg,
};

fn param_decl(kind: GpuBindingKind, idx: usize, slot: usize) -> String {
    match kind {
        GpuBindingKind::SliceU8 => format!("    device const uchar* buf{idx} [[buffer({slot})]],"),
        GpuBindingKind::SliceI8 => format!("    device const char* buf{idx} [[buffer({slot})]],"),
        GpuBindingKind::SliceI32 => format!("    device int* buf{idx} [[buffer({slot})]],"),
        GpuBindingKind::SliceF32 | GpuBindingKind::Ptr => {
            format!("    device float* buf{idx} [[buffer({slot})]],")
        }
        GpuBindingKind::F32 | GpuBindingKind::F64 => {
            format!("    constant float& p{idx} [[buffer({slot})]],")
        }
        GpuBindingKind::I32 => format!("    constant int& p{idx} [[buffer({slot})]],"),
        GpuBindingKind::I64 => format!("    constant int64_t& p{idx} [[buffer({slot})]],"),
    }
}

fn c_scalar_ty(kind: ScalarKind) -> &'static str {
    match kind {
        ScalarKind::I8 => "const device char*",
        ScalarKind::U8 => "const device uchar*",
        ScalarKind::I32 | ScalarKind::U32 => "const device int*",
        ScalarKind::I64 => "const device int64_t*",
        ScalarKind::F32 | ScalarKind::F64 => "const device float*",
    }
}

fn binop_sym(op: IrBinOp) -> &'static str {
    match op {
        IrBinOp::Add => "+", IrBinOp::Sub => "-", IrBinOp::Mul => "*",
        IrBinOp::Div => "/", IrBinOp::Rem => "%", IrBinOp::BitAnd => "&",
        IrBinOp::BitOr => "|", IrBinOp::BitXor => "^",
        IrBinOp::Shl => "<<", IrBinOp::Shr => ">>", IrBinOp::Eq => "==",
        IrBinOp::Ne => "!=", IrBinOp::Lt => "<", IrBinOp::Le => "<=",
        IrBinOp::Gt => ">", IrBinOp::Ge => ">=",
    }
}

fn fp_sym(op: IrFloatOp) -> &'static str {
    match op {
        IrFloatOp::Add => "+", IrFloatOp::Sub => "-", IrFloatOp::Mul => "*",
        IrFloatOp::Div => "/", IrFloatOp::Eq => "==", IrFloatOp::Ne => "!=",
        IrFloatOp::Lt => "<", IrFloatOp::Le => "<=", IrFloatOp::Gt => ">", IrFloatOp::Ge => ">=",
    }
}

fn msl_math_call(intr: GpuMathIntrinsic, args: &[VReg]) -> String {
    let fname = match intr {
        GpuMathIntrinsic::Sin => "sin", GpuMathIntrinsic::Cos => "cos",
        GpuMathIntrinsic::Tan => "tan", GpuMathIntrinsic::Exp => "exp",
        GpuMathIntrinsic::Ln => "log", GpuMathIntrinsic::Floor => "floor",
        GpuMathIntrinsic::Ceil => "ceil", GpuMathIntrinsic::Round => "round",
        GpuMathIntrinsic::Pow => "pow", GpuMathIntrinsic::Atan2 => "atan2",
        GpuMathIntrinsic::Min => "fmin", GpuMathIntrinsic::Max => "fmax",
        GpuMathIntrinsic::Clamp => "clamp",
    };
    let rendered: Vec<String> = args.iter().map(|v| format!("(float)v{}", v.0)).collect();
    format!("{fname}({})", rendered.join(", "))
}

fn emit_msl_mem(out: &mut String, inst: &GpuInst) -> bool {
    match inst {
        GpuInst::LoadElem { dst, ptr, idx, kind } => {
            let ty = c_scalar_ty(*kind);
            let _ = writeln!(out, "    v{} = (({ty})(uintptr_t)v{})[v{}];", dst.0, ptr.0, idx.0);
            true
        }
        GpuInst::StoreElem { ptr, idx, val, kind } => {
            let ty = match kind {
                ScalarKind::I8 => "device char*", ScalarKind::U8 => "device uchar*",
                ScalarKind::I32 | ScalarKind::U32 => "device int*", ScalarKind::I64 => "device int64_t*",
                ScalarKind::F32 | ScalarKind::F64 => "device float*",
            };
            let _ = writeln!(out, "    (({ty})(uintptr_t)v{})[v{}] = v{};", ptr.0, idx.0, val.0);
            true
        }
        _ => false,
    }
}

fn emit_msl_inst(out: &mut String, inst: &GpuInst) {
    if emit_msl_mem(out, inst) { return; }
    match inst {
        GpuInst::ConstInt { dst, val } => { let _ = writeln!(out, "    v{} = {}L;", dst.0, val); }
        GpuInst::Mov { dst, src } => { let _ = writeln!(out, "    v{} = v{};", dst.0, src.0); }
        GpuInst::IntBinOp { op, dst, lhs, rhs } => {
            let _ = writeln!(out, "    v{} = v{} {} v{};", dst.0, lhs.0, binop_sym(*op), rhs.0);
        }
        GpuInst::IntUnOp { op, dst, src } => {
            let sym = if matches!(op, IrUnOp::Neg) { "-" } else { "!" };
            let _ = writeln!(out, "    v{} = {}v{};", dst.0, sym, src.0);
        }
        GpuInst::FloatBinOp { op, dst, lhs, rhs } => {
            let _ = writeln!(out, "    v{} = (float)v{} {} (float)v{};", dst.0, lhs.0, fp_sym(*op), rhs.0);
        }
        GpuInst::MathCall { dst, intrinsic, args } => {
            let expr = msl_math_call(*intrinsic, args);
            let _ = writeln!(out, "    v{} = {expr};", dst.0);
        }
        GpuInst::BarrierWorkgroup => {
            let _ = writeln!(out, "    threadgroup_barrier(mem_flags::mem_threadgroup);");
        }
        GpuInst::ThreadIdX { dst } => { let _ = writeln!(out, "    v{} = (int64_t)gid;", dst.0); }
        GpuInst::Label(l) => { let _ = writeln!(out, "L{}: ;", l.0); }
        GpuInst::Jump(l) => { let _ = writeln!(out, "    goto L{};", l.0); }
        GpuInst::Branch { cond, then_lbl, else_lbl } => {
            let _ = writeln!(out, "    if (v{}) goto L{}; else goto L{};", cond.0, then_lbl.0, else_lbl.0);
        }
        GpuInst::Ret => { let _ = writeln!(out, "    return;"); }
        _ => {}
    }
}

pub fn emit_metal_kernel(k: &GpuKernel, start_buf: usize) -> String {
    let mut out = String::with_capacity(512);
    let _ = writeln!(out, "kernel void {}(", k.name);
    for b in &k.bindings {
        let _ = writeln!(out, "{}", param_decl(b.kind, b.index, start_buf + b.index));
    }
    let _ = writeln!(out, "    uint gid [[thread_position_in_grid]]\n) {{");
    for (v, &fp) in k.is_fp.iter().enumerate().take(k.vreg_count as usize) {
        if fp { let _ = writeln!(out, "    float v{v} = 0.0f;"); }
        else { let _ = writeln!(out, "    int64_t v{v} = 0;"); }
    }
    let _ = writeln!(out, "    (void)gid;");
    for inst in &k.insts {
        emit_msl_inst(&mut out, inst);
    }
    let _ = writeln!(out, "}}\n");
    out
}
