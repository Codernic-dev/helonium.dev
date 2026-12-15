// SPDX-License-Identifier: Apache-2.0

use crate::intern::Sym;

#[derive(Copy, Clone, Debug, PartialEq, Eq, Hash, Default)]
pub struct ModId(pub u32);

#[derive(Copy, Clone, Debug, PartialEq, Eq, Hash)]
pub struct ExprId(pub u32);

#[derive(Copy, Clone, Debug, PartialEq, Eq, Hash)]
pub struct StmtId(pub u32);

#[derive(Copy, Clone, Debug, PartialEq, Eq, Hash)]
pub struct TypeRefId(pub u32);

#[derive(Clone, Debug)]
pub enum TypeRef {
    Unit,
    Named(Sym),
    Generic { base: Sym, arg: TypeRefId },
    Generic2 { base: Sym, arg1: TypeRefId, arg2: TypeRefId },
    Ref { mutable: bool, inner: TypeRefId },
    Slice(TypeRefId),
    Fn { params: Vec<TypeRefId>, ret: Option<TypeRefId> },
}

#[derive(Copy, Clone, Debug, PartialEq, Eq)]
pub enum BinOp {
    Add,
    Sub,
    Mul,
    Div,
    Rem,
    BitAnd,
    BitOr,
    BitXor,
    Shl,
    Shr,
    Eq,
    Ne,
    Lt,
    Le,
    Gt,
    Ge,
    And,
    Or,
}

#[derive(Copy, Clone, Debug, PartialEq, Eq)]
pub enum UnOp {
    Neg,
    Not,
    Deref,
}

#[derive(Copy, Clone, Debug, PartialEq, Eq)]
pub enum AssignOp {
    Assign,
    AddAssign,
    SubAssign,
    MulAssign,
    DivAssign,
}
