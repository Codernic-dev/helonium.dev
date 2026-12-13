// SPDX-License-Identifier: Apache-2.0

use crate::ast::{Expr, ExprId, UnOp};
use super::checker_core::FnChecker;
use super::types::Ty;

impl<'a> FnChecker<'a> {
    pub(super) fn place_behind_immutable_ref(&self, mut e: ExprId) -> bool {
        let mut is_immut = false;
        loop {
            match self.ast.expr(e) {
                Expr::Field { base, .. } => {
                    let mut bty = self.out.meta(*base).ty;
                    while let Ty::Ref { mutable, inner } = *self.env.ty(bty) {
                        if !mutable {
                            is_immut = true;
                            break;
                        }
                        bty = inner;
                    }
                    if is_immut {
                        break;
                    }
                    e = *base;
                }
                Expr::Unary { op: UnOp::Deref, expr } => {
                    if let Ty::Ref { mutable: false, .. } = *self.env.ty(self.out.meta(*expr).ty) {
                        is_immut = true;
                        break;
                    }
                    e = *expr;
                }
                _ => break,
            }
        }
        is_immut
    }
}
