// SPDX-License-Identifier: Apache-2.0

use crate::sema::{Ty, TypeId};

#[derive(Copy, Clone, Debug, PartialEq, Eq)]
pub enum ScalarKind {
    I8,
    U8,
    I32,
    U32,
    I64,
    F32,
    F64,
}

impl ScalarKind {
    pub fn byte_stride(self) -> u32 {
        match self {
            Self::I8 | Self::U8 => 1,
            Self::I32 | Self::U32 | Self::F32 => 4,
            Self::I64 | Self::F64 => 8,
        }
    }

    pub fn from_ty(ty: &Ty) -> Option<Self> {
        match ty {
            Ty::I8 => Some(Self::I8),
            Ty::U8 => Some(Self::U8),
            Ty::I32 => Some(Self::I32),
            Ty::U32 => Some(Self::U32),
            Ty::I64 | Ty::Bool => Some(Self::I64),
            Ty::F32 => Some(Self::F32),
            Ty::F64 => Some(Self::F64),
            _ => None,
        }
    }

    pub fn from_type_id(ty: TypeId) -> Option<Self> {
        match ty {
            TypeId::I8 => Some(Self::I8),
            TypeId::U8 => Some(Self::U8),
            TypeId::I32 => Some(Self::I32),
            TypeId::U32 => Some(Self::U32),
            TypeId::I64 | TypeId::BOOL => Some(Self::I64),
            TypeId::F32 => Some(Self::F32),
            TypeId::F64 => Some(Self::F64),
            _ => None,
        }
    }
}

#[derive(Copy, Clone, Debug, PartialEq, Eq)]
pub enum IrFloatCastOp {
    I64ToF32,
    F32ToI64,
    F64ToF32,
    F32ToF64,
    F32Neg,
    F32Abs,
    F32Sqrt,
    F32IsNan,
}
