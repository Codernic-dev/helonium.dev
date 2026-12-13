// SPDX-License-Identifier: Apache-2.0

use crate::ast::{BinOp, Expr, ExprId};
use crate::lexer::Tok;
use super::state::Parser;

impl<'a> Parser<'a> {
    pub(crate) fn parse_contracts(&mut self) -> Result<(Option<ExprId>, Option<ExprId>), ()> {
        let mut req = None;
        let mut ens = None;
        while self.peek_is_contract() {
            if let Some(e) = self.try_parse_clause(self.interner.kw.kw_requires)? {
                req = Some(self.combine_contract_clause(req, e));
            } else if let Some(e) = self.try_parse_clause(self.interner.kw.kw_ensures)? {
                ens = Some(self.combine_contract_clause(ens, e));
            }
        }
        Ok((req, ens))
    }

    fn peek_is_contract(&self) -> bool {
        match self.peek() {
            Tok::Ident(s) => s == self.interner.kw.kw_requires || s == self.interner.kw.kw_ensures,
            _ => false,
        }
    }

    fn try_parse_clause(&mut self, kw: crate::intern::Sym) -> Result<Option<ExprId>, ()> {
        match self.peek() {
            Tok::Ident(s) if s == kw => {
                self.bump();
                let e = self.parse_expr(false)?;
                Ok(Some(e))
            }
            _ => Ok(None),
        }
    }

    fn combine_contract_clause(&mut self, prev: Option<ExprId>, next: ExprId) -> ExprId {
        match prev {
            None => next,
            Some(p) => {
                let sp = self.ast.expr_span(p).merge(self.ast.expr_span(next));
                self.ast.alloc_expr(
                    Expr::Binary {
                        op: BinOp::And,
                        lhs: p,
                        rhs: next,
                    },
                    sp,
                )
            }
        }
    }
}
