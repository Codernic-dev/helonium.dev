// SPDX-License-Identifier: Apache-2.0

use std::fmt::Write;
use crate::ir::{
    GpuBindingKind, GpuInst, GpuKernel, GpuMathIntrinsic, IrBinOp, IrFloatOp, IrUnOp, VReg,
};

fn wgsl_elem_ty(kind: GpuBindingKind) -> &'static str {
    match kind {
        GpuBindingKind::SliceU8 | GpuBindingKind::SliceI8 => "u32",
        GpuBindingKind::SliceI32 | GpuBindingKind::I32 | GpuBindingKind::I64 => "i32",
        GpuBindingKind::SliceF32 | GpuBindingKind::Ptr | GpuBindingKind::F32 | GpuBindingKind::F64 => "f32",
    }
}

fn bin_sym(op: IrBinOp) -> &'static str {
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

fn wgsl_math(intr: GpuMathIntrinsic, args: &[VReg]) -> String {
    let f = match intr {
        GpuMathIntrinsic::Sin => "sin", GpuMathIntrinsic::Cos => "cos",
        GpuMathIntrinsic::Tan => "tan", GpuMathIntrinsic::Exp => "exp",
        GpuMathIntrinsic::Ln => "log", GpuMathIntrinsic::Floor => "floor",
        GpuMathIntrinsic::Ceil => "ceil", GpuMathIntrinsic::Round => "round",
        GpuMathIntrinsic::Pow => "pow", GpuMathIntrinsic::Atan2 => "atan2",
        GpuMathIntrinsic::Min => "min", GpuMathIntrinsic::Max => "max",
        GpuMathIntrinsic::Clamp => "clamp",
    };
    let ps: Vec<String> = args.iter().map(|v| format!("f32(v{})", v.0)).collect();
    format!("{f}({})", ps.join(", "))
}

fn emit_wgsl_inst(o: &mut String, base: usize, inst: &GpuInst) {
    match inst {
        GpuInst::ConstInt { dst, val } => { let _ = writeln!(o, "    v{} = {}i;", dst.0, *val as i32); }
        GpuInst::Mov { dst, src } => { let _ = writeln!(o, "    v{} = v{};", dst.0, src.0); }
        GpuInst::IntBinOp { op, dst, lhs, rhs } => {
            let s = bin_sym(*op);
            let _ = writeln!(o, "    v{} = i32(v{} {s} v{});", dst.0, lhs.0, rhs.0);
        }
        GpuInst::IntUnOp { op, dst, src } => {
            let s = if matches!(op, IrUnOp::Neg) { "-" } else { "!" };
            let _ = writeln!(o, "    v{} = {s}v{};", dst.0, src.0);
        }
        GpuInst::FloatBinOp { op, dst, lhs, rhs } => {
            let s = fp_sym(*op);
            let _ = writeln!(o, "    v{} = f32(v{}) {s} f32(v{});", dst.0, lhs.0, rhs.0);
        }
        GpuInst::MathCall { dst, intrinsic, args } => {
            let call = wgsl_math(*intrinsic, args);
            let _ = writeln!(o, "    v{} = {call};", dst.0);
        }
        GpuInst::LoadElem { dst, idx, .. } => {
            let _ = writeln!(o, "    v{} = b_{base}[u32(v{})];", dst.0, idx.0);
        }
        GpuInst::StoreElem { idx, val, .. } => {
            let _ = writeln!(o, "    b_{base}[u32(v{})] = v{};", idx.0, val.0);
        }
        GpuInst::ThreadIdX { dst } => { let _ = writeln!(o, "    v{} = i32(gid.x);", dst.0); }
        GpuInst::BarrierWorkgroup => { let _ = writeln!(o, "    workgroupBarrier();"); }
        GpuInst::Ret => { let _ = writeln!(o, "    return;"); }
        _ => {}
    }
}

pub fn emit_wgsl_kernel(k: &GpuKernel, base_binding: usize) -> String {
    let mut o = String::with_capacity(1024);
    for b in &k.bindings {
        let slot = base_binding + b.index;
        let ty = wgsl_elem_ty(b.kind);
        let _ = writeln!(o, "@group(0) @binding({slot}) var<storage, read_write> b_{slot}: array<{ty}>;");
    }
    if k.bindings.is_empty() {
        let _ = writeln!(o, "@group(0) @binding({base_binding}) var<storage, read_write> b_{base_binding}: array<f32>;");
    }
    let _ = writeln!(o, "@compute @workgroup_size(64, 1, 1)");
    let _ = writeln!(o, "fn {}(@builtin(global_invocation_id) gid: vec3<u32>) {{", k.name);
    for v in 0..k.vreg_count as usize {
        if k.is_fp.get(v).copied().unwrap_or(false) {
            let _ = writeln!(o, "    var v{v}: f32 = 0.0;");
        } else {
            let _ = writeln!(o, "    var v{v}: i32 = 0i;");
        }
    }
    for inst in &k.insts {
        emit_wgsl_inst(&mut o, base_binding, inst);
    }
    let _ = writeln!(o, "}}\n");
    o
}
