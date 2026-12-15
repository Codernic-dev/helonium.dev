// SPDX-License-Identifier: Apache-2.0

use std::fmt::Write;
use crate::ir::{
    GpuBindingKind, GpuInst, GpuKernel, GpuMathIntrinsic, IrBinOp, IrFloatOp, ScalarKind, VReg,
};

fn ptx_param_ty(kind: GpuBindingKind) -> &'static str {
    match kind {
        GpuBindingKind::SliceU8 | GpuBindingKind::SliceI8 | GpuBindingKind::SliceI32
        | GpuBindingKind::SliceF32 | GpuBindingKind::Ptr => ".u64",
        GpuBindingKind::I32 => ".s32",
        GpuBindingKind::I64 => ".s64",
        GpuBindingKind::F32 => ".f32",
        GpuBindingKind::F64 => ".f64",
    }
}

fn reg(is_fp: &[bool], v: VReg) -> String {
    if is_fp.get(v.0 as usize).copied().unwrap_or(false) {
        format!("%f{}", v.0)
    } else {
        format!("%rd{}", v.0)
    }
}

fn emit_int_bin(o: &mut String, op: IrBinOp, d: u32, l: u32, r: u32) {
    let cmp = match op {
        IrBinOp::Eq => Some("eq"), IrBinOp::Ne => Some("ne"),
        IrBinOp::Lt => Some("lt"), IrBinOp::Le => Some("le"),
        IrBinOp::Gt => Some("gt"), IrBinOp::Ge => Some("ge"),
        _ => None,
    };
    if let Some(c) = cmp {
        let _ = writeln!(o, "    setp.{c}.s64 %p0, %rd{l}, %rd{r};");
        let _ = writeln!(o, "    selp.s64 %rd{d}, 1, 0, %p0;");
        return;
    }
    let ins = match op {
        IrBinOp::Add => "add.s64", IrBinOp::Sub => "sub.s64",
        IrBinOp::Mul => "mul.lo.s64", IrBinOp::Div => "div.s64",
        IrBinOp::Rem => "rem.s64", IrBinOp::BitAnd => "and.b64",
        IrBinOp::BitOr => "or.b64", IrBinOp::BitXor => "xor.b64",
        IrBinOp::Shl => "shl.b64", IrBinOp::Shr => "shr.s64", _ => "add.s64",
    };
    let _ = writeln!(o, "    {ins} %rd{d}, %rd{l}, %rd{r};");
}

fn emit_fp_bin(o: &mut String, op: IrFloatOp, d: u32, l: u32, r: u32) {
    let cmp = match op {
        IrFloatOp::Eq => Some("eq"), IrFloatOp::Ne => Some("ne"),
        IrFloatOp::Lt => Some("lt"), IrFloatOp::Le => Some("le"),
        IrFloatOp::Gt => Some("gt"), IrFloatOp::Ge => Some("ge"),
        _ => None,
    };
    if let Some(c) = cmp {
        let _ = writeln!(o, "    setp.{c}.f32 %p0, %f{l}, %f{r};");
        let _ = writeln!(o, "    selp.s64 %rd{d}, 1, 0, %p0;");
        return;
    }
    let ins = match op {
        IrFloatOp::Add => "add.f32", IrFloatOp::Sub => "sub.f32",
        IrFloatOp::Mul => "mul.f32", IrFloatOp::Div => "div.approx.f32",
        _ => "add.f32",
    };
    let _ = writeln!(o, "    {ins} %f{d}, %f{l}, %f{r};");
}

fn emit_math(o: &mut String, d: u32, intr: GpuMathIntrinsic, args: &[VReg]) {
    let a0 = args.first().map_or(0, |v| v.0);
    let a1 = args.get(1).map_or(a0, |v| v.0);
    match intr {
        GpuMathIntrinsic::Sin => { let _ = writeln!(o, "    sin.approx.f32 %f{d}, %f{a0};"); }
        GpuMathIntrinsic::Cos => { let _ = writeln!(o, "    cos.approx.f32 %f{d}, %f{a0};"); }
        GpuMathIntrinsic::Tan => {
            let _ = writeln!(o, "    sin.approx.f32 %ft0, %f{a0};");
            let _ = writeln!(o, "    cos.approx.f32 %ft1, %f{a0};");
            let _ = writeln!(o, "    div.approx.f32 %f{d}, %ft0, %ft1;");
        }
        GpuMathIntrinsic::Exp => {
            let _ = writeln!(o, "    mul.f32 %ft0, %f{a0}, 0F3FB8AA3B;");
            let _ = writeln!(o, "    ex2.approx.f32 %f{d}, %ft0;");
        }
        GpuMathIntrinsic::Ln => {
            let _ = writeln!(o, "    lg2.approx.f32 %ft0, %f{a0};");
            let _ = writeln!(o, "    mul.f32 %f{d}, %ft0, 0F3F317218;");
        }
        GpuMathIntrinsic::Floor => { let _ = writeln!(o, "    cvt.rmi.f32.f32 %f{d}, %f{a0};"); }
        GpuMathIntrinsic::Ceil => { let _ = writeln!(o, "    cvt.rpi.f32.f32 %f{d}, %f{a0};"); }
        GpuMathIntrinsic::Round => { let _ = writeln!(o, "    cvt.rni.f32.f32 %f{d}, %f{a0};"); }
        GpuMathIntrinsic::Min => { let _ = writeln!(o, "    min.f32 %f{d}, %f{a0}, %f{a1};"); }
        GpuMathIntrinsic::Max => { let _ = writeln!(o, "    max.f32 %f{d}, %f{a0}, %f{a1};"); }
        GpuMathIntrinsic::Clamp => {
            let a2 = args.get(2).map_or(a1, |v| v.0);
            let _ = writeln!(o, "    max.f32 %ft0, %f{a0}, %f{a1};");
            let _ = writeln!(o, "    min.f32 %f{d}, %ft0, %f{a2};");
        }
        GpuMathIntrinsic::Pow => {
            let _ = writeln!(o, "    lg2.approx.f32 %ft0, %f{a0};");
            let _ = writeln!(o, "    mul.f32 %ft0, %ft0, %f{a1};");
            let _ = writeln!(o, "    ex2.approx.f32 %f{d}, %ft0;");
        }
        GpuMathIntrinsic::Atan2 => { let _ = writeln!(o, "    div.approx.f32 %f{d}, %f{a0}, %f{a1};"); }
    }
}

fn emit_mem(o: &mut String, inst: &GpuInst) -> bool {
    match inst {
        GpuInst::LoadElem { dst, ptr, idx, kind } => {
            let stride = kind.byte_stride();
            let _ = writeln!(o, "    mul.lo.s64 %ru0, %rd{}, {stride};", idx.0);
            let _ = writeln!(o, "    add.u64 %ru0, %rd{}, %ru0;", ptr.0);
            let op = match kind {
                ScalarKind::I8 => "ld.global.s8", ScalarKind::U8 => "ld.global.u8",
                ScalarKind::I32 => "ld.global.s32", ScalarKind::U32 => "ld.global.u32",
                ScalarKind::I64 => "ld.global.s64", ScalarKind::F32 | ScalarKind::F64 => "ld.global.f32",
            };
            let prefix = if matches!(kind, ScalarKind::F32 | ScalarKind::F64) { "%f" } else { "%rd" };
            let _ = writeln!(o, "    {op} {prefix}{}, [%ru0];", dst.0);
            true
        }
        GpuInst::StoreElem { ptr, idx, val, kind } => {
            let stride = kind.byte_stride();
            let _ = writeln!(o, "    mul.lo.s64 %ru0, %rd{}, {stride};", idx.0);
            let _ = writeln!(o, "    add.u64 %ru0, %rd{}, %ru0;", ptr.0);
            let op = match kind {
                ScalarKind::I8 | ScalarKind::U8 => "st.global.u8",
                ScalarKind::I32 | ScalarKind::U32 => "st.global.s32",
                ScalarKind::I64 => "st.global.s64", ScalarKind::F32 | ScalarKind::F64 => "st.global.f32",
            };
            let prefix = if matches!(kind, ScalarKind::F32 | ScalarKind::F64) { "%f" } else { "%rd" };
            let _ = writeln!(o, "    {op} [%ru0], {prefix}{};", val.0);
            true
        }
        _ => false,
    }
}

fn emit_ptx_inst(o: &mut String, is_fp: &[bool], inst: &GpuInst) {
    if emit_mem(o, inst) { return; }
    match inst {
        GpuInst::ConstInt { dst, val } => { let _ = writeln!(o, "    mov.s64 %rd{}, {val};", dst.0); }
        GpuInst::Mov { dst, src } => {
            let _ = writeln!(o, "    mov.s64 {}, {};", reg(is_fp, *dst), reg(is_fp, *src));
        }
        GpuInst::IntBinOp { op, dst, lhs, rhs } => emit_int_bin(o, *op, dst.0, lhs.0, rhs.0),
        GpuInst::IntUnOp { op, dst, src } => {
            let ins = if matches!(op, crate::ir::IrUnOp::Neg) { "neg.s64" } else { "not.b64" };
            let _ = writeln!(o, "    {ins} %rd{}, %rd{};", dst.0, src.0);
        }
        GpuInst::FloatBinOp { op, dst, lhs, rhs } => emit_fp_bin(o, *op, dst.0, lhs.0, rhs.0),
        GpuInst::MathCall { dst, intrinsic, args } => emit_math(o, dst.0, *intrinsic, args),
        GpuInst::BarrierWorkgroup => { let _ = writeln!(o, "    bar.sync 0;"); }
        GpuInst::ThreadIdX { dst } => { let _ = writeln!(o, "    cvt.s64.u32 %rd{}, %r3;", dst.0); }
        GpuInst::Label(l) => { let _ = writeln!(o, "L{}:", l.0); }
        GpuInst::Jump(l) => { let _ = writeln!(o, "    bra L{};", l.0); }
        GpuInst::Branch { cond, then_lbl, else_lbl } => {
            let _ = writeln!(o, "    setp.ne.s64 %p1, %rd{}, 0;", cond.0);
            let _ = writeln!(o, "    @%p1 bra L{};\n    bra L{};", then_lbl.0, else_lbl.0);
        }
        GpuInst::Ret => { let _ = writeln!(o, "    ret;"); }
        _ => {}
    }
}

pub fn emit_ptx_kernel(k: &GpuKernel) -> String {
    let mut o = String::with_capacity(1024);
    let _ = writeln!(o, ".visible .entry {}(", k.name);
    for (i, b) in k.bindings.iter().enumerate() {
        let comma = if i + 1 < k.bindings.len() { "," } else { "" };
        let _ = writeln!(o, "    .param {} p{}{comma}", ptx_param_ty(b.kind), b.index);
    }
    let _ = writeln!(o, ") {{");
    let vcnt = k.vreg_count.max(4);
    let _ = writeln!(o, "    .reg .pred %p<4>;");
    let _ = writeln!(o, "    .reg .u32 %r<4>;");
    let _ = writeln!(o, "    .reg .u64 %ru<2>;");
    let _ = writeln!(o, "    .reg .s64 %rd<{vcnt}>;");
    let _ = writeln!(o, "    .reg .f32 %f<{vcnt}>, %ft0, %ft1;");
    let _ = writeln!(o, "    mov.u32 %r0, %ctaid.x;\n    mov.u32 %r1, %ntid.x;");
    let _ = writeln!(o, "    mov.u32 %r2, %tid.x;\n    mad.lo.u32 %r3, %r0, %r1, %r2;");
    for inst in &k.insts {
        emit_ptx_inst(&mut o, &k.is_fp, inst);
    }
    let _ = writeln!(o, "    ret;\n}}\n");
    o
}
