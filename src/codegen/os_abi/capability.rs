// SPDX-License-Identifier: Apache-2.0

use crate::codegen::Target;
use crate::ir::{Inst, IrModule, RtOp};

fn is_win_or_mac_x64_op(target: Target, op_val: u32) -> Option<bool> {
    if target == Target::WindowsX64 {
        return Some(matches!(op_val, x if x == RtOp::StrConcat as u32 || x == RtOp::StrEq as u32 || x == RtOp::CliEprintln as u32));
    }
    if target == Target::MacosX64 {
        return Some(matches!(
            op_val,
            x if x == RtOp::StrConcat as u32 || x == RtOp::StrEq as u32 || x == RtOp::CliEprintln as u32
                || x == RtOp::FsReadToString as u32 || x == RtOp::FsWrite as u32
                || x == RtOp::FsExists as u32 || x == RtOp::FsRemove as u32
        ));
    }
    None
}

pub(in crate::codegen) fn is_supported_os_rt_op(target: Target, op_val: u32) -> bool {
    if let Some(res) = is_win_or_mac_x64_op(target, op_val) {
        return res;
    }
    let common = matches!(
        op_val,
        x if x == RtOp::StrConcat as u32 || x == RtOp::StrEq as u32 || x == RtOp::StrContains as u32
            || x == RtOp::StrStartsWith as u32 || x == RtOp::StrTrim as u32 || x == RtOp::StrParseI64 as u32
            || x == RtOp::IntToStr as u32 || x == RtOp::BoolToStr as u32 || x == RtOp::CliEprintln as u32
            || x == RtOp::FsReadToString as u32 || x == RtOp::FsWrite as u32 || x == RtOp::FsAppend as u32
            || x == RtOp::FsExists as u32 || x == RtOp::FsRemove as u32
    );
    if common { return true; }
    matches!(target, Target::LinuxX64 | Target::LinuxArm64 | Target::MacosArm64) && is_supported_extended_rt_op(op_val)
}

fn is_supported_extended_rt_op(op_val: u32) -> bool {
    matches!(
        op_val,
        x if (x >= RtOp::VecNew as u32 && x <= RtOp::VecPopScalar as u32)
            || x == RtOp::CliArgCount as u32
            || x == RtOp::CliArg as u32
            || x == RtOp::FsReadBytes as u32
            || x == RtOp::FsWriteBytes as u32
            || (x >= RtOp::BytesNew as u32 && x <= RtOp::BytesToHex as u32)
            || x == RtOp::BytesClone as u32
            || x == RtOp::BytesIsEmpty as u32
            || (x >= RtOp::VecMultiFree as u32 && x <= RtOp::DemingTensorFree as u32)
    )
}

fn check_func_insts_supported(insts: &[Inst], target: Target) -> bool {
    for inst in insts {
        match inst {
            Inst::Spawn { .. } => return false,
            Inst::RtCall { op, .. } if !is_supported_os_rt_op(target, *op) => return false,
            _ => {}
        }
    }
    true
}

pub fn can_emit_freestanding_os(ir: &IrModule, target: Target) -> bool {
    if !matches!(
        target,
        Target::LinuxX64
            | Target::LinuxArm64
            | Target::MacosArm64
            | Target::MacosX64
            | Target::MacosUniversal
            | Target::WindowsX64
    ) {
        return false;
    }
    let check_tgt = if target == Target::MacosUniversal { Target::MacosX64 } else { target };
    for f in &ir.funcs {
        if !check_func_insts_supported(&f.insts, check_tgt) {
            return false;
        }
    }
    true
}
