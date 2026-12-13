// SPDX-License-Identifier: Apache-2.0

use super::state::Parser;
use crate::ast::{BinOp, Expr, ExprId, UnOp};
use crate::lexer::Tok;

impl<'a> Parser<'a> {
    pub(crate) fn parse_expr(&mut self, allow_struct_lit: bool) -> Result<ExprId, ()> {
        self.parse_prec(1, allow_struct_lit)
    }

    pub(crate) fn binop_info(tok: Tok) -> Option<(BinOp, u8)> {
        match tok {
            Tok::PipePipe => Some((BinOp::Or, 1)),
            Tok::AmpAmp => Some((BinOp::And, 2)),
            Tok::EqEq => Some((BinOp::Eq, 3)),
            Tok::BangEq => Some((BinOp::Ne, 3)),
            Tok::Lt => Some((BinOp::Lt, 4)),
            Tok::Le => Some((BinOp::Le, 4)),
            Tok::Gt => Some((BinOp::Gt, 4)),
            Tok::Ge => Some((BinOp::Ge, 4)),
            Tok::Plus => Some((BinOp::Add, 5)),
            Tok::Minus => Some((BinOp::Sub, 5)),
            Tok::Star => Some((BinOp::Mul, 6)),
            Tok::Slash => Some((BinOp::Div, 6)),
            Tok::Percent => Some((BinOp::Rem, 6)),
            _ => None,
        }
    }

    pub(crate) fn parse_prec(&mut self, min_prec: u8, allow_struct_lit: bool) -> Result<ExprId, ()> {
        let mut lhs = self.parse_prefix(allow_struct_lit)?;
        while let Some((op, prec)) = Self::binop_info(self.peek()) {
            if prec < min_prec {
                break;
            }
            self.bump();
            let rhs = self.parse_prec(prec + 1, allow_struct_lit)?;
            let sp = self.ast.expr_span(lhs).merge(self.ast.expr_span(rhs));
            lhs = self.ast.alloc_expr(Expr::Binary { op, lhs, rhs }, sp);
        }
        Ok(lhs)
    }

    pub(crate) fn parse_prefix(&mut self, allow_struct_lit: bool) -> Result<ExprId, ()> {
        match self.peek() {
            Tok::Minus => {
                let (_, start) = self.bump();
                let expr = self.parse_prefix(allow_struct_lit)?;
                let sp = start.merge(self.ast.expr_span(expr));
                Ok(self.ast.alloc_expr(Expr::Unary { op: UnOp::Neg, expr }, sp))
            }
            Tok::Bang => {
                let (_, start) = self.bump();
                let expr = self.parse_prefix(allow_struct_lit)?;
                let sp = start.merge(self.ast.expr_span(expr));
                Ok(self.ast.alloc_expr(Expr::Unary { op: UnOp::Not, expr }, sp))
            }
            Tok::Star => {
                let (_, start) = self.bump();
                let expr = self.parse_prefix(allow_struct_lit)?;
                let sp = start.merge(self.ast.expr_span(expr));
                Ok(self.ast.alloc_expr(Expr::Unary { op: UnOp::Deref, expr }, sp))
            }
            Tok::Amp => {
                let (_, start) = self.bump();
                let mutable = self.eat(Tok::KwMut);
                let expr = self.parse_prefix(allow_struct_lit)?;
                let sp = start.merge(self.ast.expr_span(expr));
                Ok(self.ast.alloc_expr(Expr::Borrow { mutable, expr }, sp))
            }
            _ => {
                let base = self.parse_primary(allow_struct_lit)?;
                self.parse_postfix_chain(base)
            }
        }
    }

    fn parse_postfix_chain(&mut self, mut base: ExprId) -> Result<ExprId, ()> {
        while matches!(self.peek(), Tok::Dot | Tok::Question | Tok::QuestionQuestion) {
            if self.eat(Tok::QuestionQuestion) {
                let sp = self.ast.expr_span(base).merge(self.prev_span());
                let t1 = self.ast.alloc_expr(Expr::Try(base), sp);
                base = self.ast.alloc_expr(Expr::Try(t1), sp);
                continue;
            }
            if self.eat(Tok::Question) {
                let sp = self.ast.expr_span(base).merge(self.prev_span());
                base = self.ast.alloc_expr(Expr::Try(base), sp);
                continue;
            }
            self.expect_tok(Tok::Dot, "'.' in postfix chain")?;
            let (member, msp) = self.expect_ident("field or method name after '.'")?;
            if self.eat(Tok::LParen) {
                let args = self.parse_arg_list()?;
                let end = self.expect_tok(Tok::RParen, "')' after method arguments")?;
                let sp = self.ast.expr_span(base).merge(end);
                base = self.ast.alloc_expr(
                    Expr::MethodCall {
                        receiver: base,
                        method: member,
                        method_span: msp,
                        args,
                    },
                    sp,
                );
            } else {
                let sp = self.ast.expr_span(base).merge(msp);
                base = self.ast.alloc_expr(Expr::Field { base, field: member }, sp);
            }
        }
        Ok(base)
    }

    pub(crate) fn parse_arg_list(&mut self) -> Result<Vec<ExprId>, ()> {
        let mut args = Vec::new();
        while self.peek() != Tok::RParen && self.peek() != Tok::Eof {
            args.push(self.parse_expr(true)?);
            if !self.eat(Tok::Comma) {
                break;
            }
        }
        Ok(args)
    }
}
