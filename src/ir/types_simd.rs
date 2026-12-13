// SPDX-License-Identifier: Apache-2.0

#[derive(Copy, Clone, Debug, PartialEq, Eq)]
pub enum IrSimdOp {
    F64Dot,
    F64Add,
    F64Mul,
    F64Axpy,
    F64Sum,
    I8Dot,
    I32HAdd,
    F32Fma,
    TernaryMatVec,
}
