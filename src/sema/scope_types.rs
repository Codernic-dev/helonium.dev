// SPDX-License-Identifier: Apache-2.0

use std::collections::HashMap;

use crate::ast::ModId;
use crate::intern::Sym;
use crate::rt::RtOp;
use crate::span::Span;

use super::types::{EnumId, FuncId, LocalId, PortId, StructId, TypeId};

#[derive(Clone, Debug, Default)]
pub struct ModScope {
    pub structs: HashMap<Sym, (StructId, bool, ModId)>,
    pub enums: HashMap<Sym, (EnumId, bool, ModId)>,
    pub ports: HashMap<Sym, (PortId, bool, ModId)>,
    pub funcs: HashMap<Sym, (FuncId, bool, ModId)>,
    pub submods: HashMap<Sym, ModId>,
}

#[derive(Copy, Clone, Debug)]
pub struct FieldAccessInfo {
    pub slot_offset: u32,
    pub deref_count: u8,
}

#[derive(Copy, Clone, Debug, PartialEq, Eq)]
pub enum ReceiverBorrow {
    None,
    Move,
    Shared { deref_count: u8 },
    Mutable { deref_count: u8 },
}

#[derive(Copy, Clone, Debug, PartialEq, Eq)]
pub enum IntrinsicOp {
    IntToF64,
    F64ToInt,
    F64Sqrt,
    F64Abs,
    F64IsNan,
    ToI8,
    ToU8,
    ToI32,
    ToU32,
    ToI64,
    ToF32,
    ToF64,
    F32Sqrt,
    F32Abs,
    F32IsNan,
    SliceLen,
    SliceIsEmpty,
    SliceGet,
    SliceSet,
    SliceSubslice,
}

#[derive(Copy, Clone, Debug)]
pub enum CallKind {
    User(FuncId),
    UserMethod { func: FuncId, recv_mode: ReceiverBorrow },
    PortMethod { port_id: PortId, method_idx: u32, recv_mode: ReceiverBorrow },
    ServiceWire { struct_id: StructId },
    JsonSchema { struct_id: StructId },
    Print { newline: bool },
    AssertEq,
    Rt { op: RtOp, extra_const0: Option<u64>, recv_mode: ReceiverBorrow },
    HttpRespond { is_json: bool, recv_mode: ReceiverBorrow },
    DerivedToJson { struct_id: StructId, deref_count: u8 },
    SpawnTask { target_fn: FuncId },
    SpawnClosure,
    SyncClosure { op: RtOp },
    ClosureCall { local_id: LocalId },
    ExternC { sym_name: Sym },
    PluginLoad { port_id: PortId },
    Intrinsic { op: IntrinsicOp, recv_mode: ReceiverBorrow },
    Simd(crate::ir::IrSimdOp),
    OptionSome,
    OptionNone,
    ResultOk,
    ResultErr,
    OptionIsSome,
    OptionIsNone,
    OptionUnwrapOr,
    ResultIsOk,
    ResultErrMethod,
    ResultUnwrapOr,
}

#[derive(Copy, Clone, Debug, Default)]
pub struct ExprMeta {
    pub ty: TypeId,
    pub local: Option<LocalId>,
    pub field: Option<FieldAccessInfo>,
    pub enum_init: Option<(EnumId, u32)>,
    pub call: Option<CallKind>,
    pub port_coerce: Option<(PortId, u32)>,
    pub closure_id: Option<u32>,
    pub skip_bounds_check: bool,
}

#[derive(Clone, Debug)]
pub struct LocalInfo {
    pub name: Sym,
    pub ty: TypeId,
    pub mutable: bool,
    pub span: Span,
}
