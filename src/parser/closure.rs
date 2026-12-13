// SPDX-License-Identifier: Apache-2.0

use super::state::Parser;
use crate::ast::{Block, ClosureParam, Expr, ExprId, TypeRef, TypeRefId};
use crate::lexer::Tok;
use crate::span::Span;

impl<'a> Parser<'a> {
    pub(crate) fn parse_fn_type(&mut self, sym_sp: Span) -> Result<TypeRefId, ()> {
        self.bump();
        let mut params = Vec::new();
        while self.peek() != Tok::RParen && self.peek() != Tok::Eof {
            params.push(self.parse_type()?);
            if !self.eat(Tok::Comma) {
                break;
            }
        }
        let mut end = self.expect_tok(Tok::RParen, "')' in Fn(...) type")?;
        let ret = if self.eat(Tok::Arrow) {
            let r = self.parse_type()?;
            end = self.ast.ty_span(r);
            Some(r)
        } else {
            None
        };
        Ok(self.ast.alloc_ty(TypeRef::Fn { params, ret }, sym_sp.merge(end)))
    }

    pub(crate) fn parse_closure(&mut self) -> Result<ExprId, ()> {
        let start = self.span();
        self.parse_closure_with_move(false, start)
    }

    pub(crate) fn parse_closure_with_move(&mut self, is_move: bool, start: Span) -> Result<ExprId, ()> {
        let params = if self.eat(Tok::PipePipe) {
            Vec::new()
        } else {
            self.expect_tok(Tok::Pipe, "'|' in closure parameter list")?;
            let list = self.parse_closure_params()?;
            self.expect_tok(Tok::Pipe, "'|' after closure parameters")?;
            list
        };
        let ret_ty = if self.eat(Tok::Arrow) {
            Some(self.parse_type()?)
        } else {
            None
        };
        let body = if self.peek() == Tok::LBrace {
            self.parse_block()?
        } else {
            let tail_expr = self.parse_expr(true)?;
            let sp = self.ast.expr_span(tail_expr);
            Block { stmts: Vec::new(), tail: Some(tail_expr), span: sp }
        };
        let end = body.span;
        Ok(self.ast.alloc_expr(Expr::Closure { is_move, params, ret_ty, body }, start.merge(end)))
    }

    fn parse_closure_params(&mut self) -> Result<Vec<ClosureParam>, ()> {
        let mut params = Vec::new();
        while self.peek() != Tok::Pipe && self.peek() != Tok::Eof {
            let p_start = self.span();
            let mutable = self.eat(Tok::KwMut);
            let (name, nsp) = self.expect_ident("closure parameter name")?;
            let ty = if self.eat(Tok::Colon) {
                Some(self.parse_type()?)
            } else {
                None
            };
            let p_end = ty.map(|t| self.ast.ty_span(t)).unwrap_or(nsp);
            params.push(ClosureParam { name, mutable, ty, span: p_start.merge(p_end) });
            if !self.eat(Tok::Comma) {
                break;
            }
        }
        Ok(params)
    }
}
