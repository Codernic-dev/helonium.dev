// SPDX-License-Identifier: Apache-2.0

use crate::sema::FuncId;
pub use super::types_compact::{IrFloatCastOp, ScalarKind};
pub use super::types_simd::IrSimdOp;

#[derive(Copy, Clone, Debug, PartialEq, Eq, Hash)]
pub struct VReg(pub u32);

#[derive(Copy, Clone, Debug, PartialEq, Eq, Hash)]
pub struct LabelId(pub u32);

#[derive(Copy, Clone, Debug, PartialEq, Eq)]
pub enum IrBinOp { Add, Sub, Mul, Div, Rem, BitAnd, BitOr, BitXor, Shl, Shr, Eq, Ne, Lt, Le, Gt, Ge }

#[derive(Copy, Clone, Debug, PartialEq, Eq)]
pub enum IrUnOp { Neg, Not }

#[derive(Copy, Clone, Debug, PartialEq, Eq)]
pub enum IrFloatOp { Add, Sub, Mul, Div, Eq, Ne, Lt, Le, Gt, Ge }

#[derive(Copy, Clone, Debug, PartialEq, Eq)]
pub enum IrFloatUnOp {
    Neg,
    Sqrt,
    Abs,
    IsNan,
    IntToF64,
    F64ToInt,
}

#[derive(Clone, Debug)]
pub enum Inst {
    ConstInt {
        dst: VReg,
        val: i64,
    },
    ConstStrPtr {
        dst: VReg,
        str_id: u32,
    },
    StackAddr {
        dst: VReg,
        byte_offset: u32,
    },
    Load64 {
        dst: VReg,
        addr: VReg,
        offset: i32,
    },
    Store64 {
        src: VReg,
        addr: VReg,
        offset: i32,
    },
    Mov {
        dst: VReg,
        src: VReg,
    },
    BinOp {
        op: IrBinOp,
        dst: VReg,
        lhs: VReg,
        rhs: VReg,
    },
    UnOp {
        op: IrUnOp,
        dst: VReg,
        src: VReg,
    },
    FloatBinOp {
        op: IrFloatOp,
        dst: VReg,
        lhs: VReg,
        rhs: VReg,
    },
    FloatUnOp {
        op: IrFloatUnOp,
        dst: VReg,
        src: VReg,
    },
    Label(LabelId),
    Jump(LabelId),
    Branch {
        cond: VReg,
        then_lbl: LabelId,
        else_lbl: LabelId,
    },
    Call {
        dst: Option<VReg>,
        func: FuncId,
        args: Vec<VReg>,
    },
    CallPair {
        dst0: VReg,
        dst1: VReg,
        func: FuncId,
        args: Vec<VReg>,
    },
    CallIndirect { dst: Option<VReg>, fn_ptr: VReg, args: Vec<VReg> },
    LoadFuncAddr { dst: VReg, func: FuncId },
    TrampAddr { dst: VReg },
    RtCall {
        op: u32,
        args: Vec<VReg>,
        ret_slots: u32,
        dst: Option<VReg>,
    },
    Spawn {
        dst: VReg,
        func: FuncId,
        returns_pair: bool,
        param_count: u32,
        str_mask: u64,
        flat_args: Vec<VReg>,
    },
    PrintInt {
        val: VReg,
        newline: bool,
    },
    PrintBool {
        val: VReg,
        newline: bool,
    },
    PrintStr {
        ptr: VReg,
        len: VReg,
        newline: bool,
    },
    Exit {
        code: VReg,
    },
    Ret {
        val: Option<VReg>,
    },
    RetPair {
        v0: VReg,
        v1: VReg,
    },
    SimdOp {
        op: IrSimdOp,
        dst: Option<VReg>,
        args: Vec<VReg>,
    },
    LoadElem {
        dst: VReg,
        ptr: VReg,
        idx: VReg,
        kind: ScalarKind,
    },
    StoreElem {
        ptr: VReg,
        idx: VReg,
        val: VReg,
        kind: ScalarKind,
    },
    IntCast {
        dst: VReg,
        src: VReg,
        kind: ScalarKind,
    },
    Float32BinOp {
        op: IrFloatOp,
        dst: VReg,
        lhs: VReg,
        rhs: VReg,
    },
    FloatCast {
        dst: VReg,
        src: VReg,
        op: IrFloatCastOp,
    },
}

#[derive(Copy, Clone, Debug)]
pub(super) enum IrVal {
    Unit,
    Scalar(VReg),
    AggPtr(VReg),
}
