// SPDX-License-Identifier: Apache-2.0

use super::{
    IrBinOp, IrFloatCastOp, IrFloatOp, IrFloatUnOp, IrParamKind, IrUnOp, LabelId, ScalarKind, VReg,
};

#[derive(Copy, Clone, Debug, PartialEq, Eq)]
pub enum GpuBindingKind {
    SliceU8,
    SliceI8,
    SliceI32,
    SliceF32,
    Ptr,
    I32,
    I64,
    F32,
    F64,
}

impl GpuBindingKind {
    pub fn from_ir_param(kind: IrParamKind) -> Self {
        match kind {
            IrParamKind::SliceU8 => Self::SliceU8,
            IrParamKind::SliceI8 => Self::SliceI8,
            IrParamKind::SliceI32 => Self::SliceI32,
            IrParamKind::SliceF32 => Self::SliceF32,
            IrParamKind::Ptr => Self::Ptr,
            IrParamKind::I32 => Self::I32,
            IrParamKind::I64 => Self::I64,
            IrParamKind::F32 => Self::F32,
            IrParamKind::F64 => Self::F64,
        }
    }

    pub fn is_buffer(self) -> bool {
        matches!(
            self,
            Self::SliceU8 | Self::SliceI8 | Self::SliceI32 | Self::SliceF32 | Self::Ptr
        )
    }
}

#[derive(Copy, Clone, Debug, PartialEq, Eq)]
pub enum GpuKernelFlavor {
    GenericSimt,
    BitNetTernaryMatVec,
}

#[derive(Copy, Clone, Debug, PartialEq, Eq)]
pub enum GpuMathIntrinsic {
    Sin,
    Cos,
    Tan,
    Exp,
    Ln,
    Floor,
    Ceil,
    Round,
    Pow,
    Atan2,
    Min,
    Max,
    Clamp,
}

impl GpuMathIntrinsic {
    pub fn from_rt_op(op: u32) -> Option<Self> {
        match op {
            390 | 403 => Some(Self::Sin),
            391 | 404 => Some(Self::Cos),
            392 | 405 => Some(Self::Tan),
            393 | 406 => Some(Self::Exp),
            394 | 407 => Some(Self::Ln),
            395 | 408 => Some(Self::Floor),
            396 | 409 => Some(Self::Ceil),
            397 | 410 => Some(Self::Round),
            398 | 411 => Some(Self::Pow),
            399 | 412 => Some(Self::Atan2),
            400 | 413 => Some(Self::Min),
            401 | 414 => Some(Self::Max),
            402 | 415 => Some(Self::Clamp),
            _ => None,
        }
    }
}

#[derive(Clone, Debug)]
pub enum GpuInst {
    ConstInt { dst: VReg, val: i64 },
    Mov { dst: VReg, src: VReg },
    IntBinOp { op: IrBinOp, dst: VReg, lhs: VReg, rhs: VReg },
    IntUnOp { op: IrUnOp, dst: VReg, src: VReg },
    FloatBinOp { op: IrFloatOp, dst: VReg, lhs: VReg, rhs: VReg },
    FloatUnOp { op: IrFloatUnOp, dst: VReg, src: VReg },
    FloatCast { dst: VReg, src: VReg, op: IrFloatCastOp },
    IntCast { dst: VReg, src: VReg, kind: ScalarKind },
    LoadElem { dst: VReg, ptr: VReg, idx: VReg, kind: ScalarKind },
    StoreElem { ptr: VReg, idx: VReg, val: VReg, kind: ScalarKind },
    MathCall { dst: VReg, intrinsic: GpuMathIntrinsic, args: Vec<VReg> },
    ThreadIdX { dst: VReg },
    GroupIdX { dst: VReg },
    GroupSizeX { dst: VReg },
    BarrierWorkgroup,
    Label(LabelId),
    Jump(LabelId),
    Branch { cond: VReg, then_lbl: LabelId, else_lbl: LabelId },
    Ret,
}

#[derive(Clone, Debug)]
pub struct GpuBinding {
    pub index: usize,
    pub kind: GpuBindingKind,
}

#[derive(Clone, Debug)]
pub struct GpuKernel {
    pub name: String,
    pub flavor: GpuKernelFlavor,
    pub bindings: Vec<GpuBinding>,
    pub vreg_count: u32,
    pub label_count: u32,
    pub is_fp: Vec<bool>,
    pub insts: Vec<GpuInst>,
}

#[derive(Clone, Debug)]
pub struct GpuIrModule {
    pub kernels: Vec<GpuKernel>,
}
