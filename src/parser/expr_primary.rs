// SPDX-License-Identifier: Apache-2.0

use super::state::Parser;
use crate::ast::{Expr, ExprId, MatchArm, Pattern, TypeRefId};
use crate::intern::Sym;
use crate::lexer::Tok;
use crate::span::{Diagnostic, Span};

impl<'a> Parser<'a> {
    fn parse_primary_literal(&mut self) -> Option<ExprId> {
        let (expr, sp) = match self.peek() {
            Tok::Int(v) => (Expr::Int(v), self.bump().1),
            Tok::Float(v) => (Expr::Float(v), self.bump().1),
            Tok::KwTrue => (Expr::Bool(true), self.bump().1),
            Tok::KwFalse => (Expr::Bool(false), self.bump().1),
            Tok::Str(sym) => (Expr::Str(sym), self.bump().1),
            _ => return None,
        };
        Some(self.ast.alloc_expr(expr, sp))
    }

    pub(crate) fn parse_primary(&mut self, allow_struct_lit: bool) -> Result<ExprId, ()> {
        if let Some(lit) = self.parse_primary_literal() {
            return Ok(lit);
        }
        match self.peek() {
            Tok::LParen => {
                let (_, start) = self.bump();
                if self.eat(Tok::RParen) {
                    return Ok(self.ast.alloc_expr(Expr::Unit, start.merge(self.prev_span())));
                }
                let inner = self.parse_expr(true)?;
                self.expect_tok(Tok::RParen, "')'")?;
                Ok(inner)
            }
            Tok::LBrace => {
                let blk = self.parse_block()?;
                let sp = blk.span;
                Ok(self.ast.alloc_expr(Expr::Block(blk), sp))
            }
            Tok::KwIf => self.parse_if(),
            Tok::KwMatch => self.parse_match(),
            Tok::QuestionQuestion => {
                let (_, sp) = self.bump();
                Ok(self.ast.alloc_expr(Expr::Hole, sp))
            }
            Tok::Pipe | Tok::PipePipe => self.parse_closure(),
            Tok::Ident(name) => {
                let (_, id_sp) = self.bump();
                self.parse_ident_expr(name, id_sp, allow_struct_lit)
            }
            _ => {
                self.diags.push(Diagnostic::error(
                    "E0016",
                    self.span(),
                    format!("expected expression, found {:?}", self.peek()),
                ));
                Err(())
            }
        }
    }

    fn parse_ident_expr(&mut self, name: Sym, id_sp: Span, allow_struct: bool) -> Result<ExprId, ()> {
        if name == self.interner.kw.kw_move && matches!(self.peek(), Tok::Pipe | Tok::PipePipe) {
            return self.parse_closure_with_move(true, id_sp);
        }
        if self.eat(Tok::ColonColon) {
            return self.parse_path_call(name, id_sp, allow_struct);
        }
        if self.eat(Tok::LParen) {
            let args = self.parse_arg_list()?;
            let end = self.expect_tok(Tok::RParen, "')'")?;
            let call = Expr::Call { callee: name, callee_span: id_sp, type_args: Vec::new(), args };
            return Ok(self.ast.alloc_expr(call, id_sp.merge(end)));
        }
        if allow_struct && self.peek() == Tok::LBrace && self.looks_like_struct_init() {
            return self.parse_struct_literal(name, id_sp, Vec::new());
        }
        Ok(self.ast.alloc_expr(Expr::Var(name), id_sp))
    }

    fn parse_path_call(&mut self, name: Sym, id_sp: Span, allow_struct: bool) -> Result<ExprId, ()> {
        let mut type_args = Vec::new();
        if self.eat(Tok::Lt) {
            while self.peek() != Tok::Gt && self.peek() != Tok::Eof {
                type_args.push(self.parse_type()?);
                if !self.eat(Tok::Comma) { break; }
            }
            self.expect_tok(Tok::Gt, "'>' in turbofish '::<T>'")?;
            if self.eat(Tok::LParen) {
                let args = self.parse_arg_list()?;
                let end = self.expect_tok(Tok::RParen, "')'")?;
                return Ok(self.ast.alloc_expr(Expr::Call { callee: name, callee_span: id_sp, type_args, args }, id_sp.merge(end)));
            }
            if allow_struct && self.peek() == Tok::LBrace && self.looks_like_struct_init() {
                return self.parse_struct_literal(name, id_sp, type_args);
            }
            self.expect_tok(Tok::ColonColon, "'::' after '::<T>'")?;
        }
        let (type_arg, type_arg2) = (type_args.first().copied(), type_args.get(1).copied());
        let (member, msp) = self.expect_ident("identifier after '::'")?;
        if self.eat(Tok::LParen) {
            let args = self.parse_arg_list()?;
            let end = self.expect_tok(Tok::RParen, "')'")?;
            let expr = Expr::PathCall {
                ns: name, ns_span: id_sp, type_arg, type_arg2, member, member_span: msp, has_parens: true, args,
            };
            Ok(self.ast.alloc_expr(expr, id_sp.merge(end)))
        } else {
            let expr = Expr::PathCall {
                ns: name, ns_span: id_sp, type_arg, type_arg2, member, member_span: msp, has_parens: false, args: Vec::new(),
            };
            Ok(self.ast.alloc_expr(expr, id_sp.merge(msp)))
        }
    }

    fn parse_struct_literal(&mut self, name: Sym, id_sp: Span, type_args: Vec<TypeRefId>) -> Result<ExprId, ()> {
        self.bump();
        let mut fields = Vec::new();
        while self.peek() != Tok::RBrace && self.peek() != Tok::Eof {
            let (fname, fsp) = self.expect_ident("field name")?;
            let val = if self.eat(Tok::Colon) {
                self.parse_expr(true)?
            } else {
                self.ast.alloc_expr(Expr::Var(fname), fsp)
            };
            fields.push((fname, val, fsp.merge(self.ast.expr_span(val))));
            if !self.eat(Tok::Comma) {
                break;
            }
        }
        let end = self.expect_tok(Tok::RBrace, "'}'")?;
        Ok(self.ast.alloc_expr(Expr::StructInit { name, type_args, fields }, id_sp.merge(end)))
    }

    fn looks_like_struct_init(&self) -> bool {
        match self.peek_n(1) {
            Tok::RBrace => true,
            Tok::Ident(_) => matches!(self.peek_n(2), Tok::Colon | Tok::Comma | Tok::RBrace),
            _ => false,
        }
    }

    pub(crate) fn parse_if(&mut self) -> Result<ExprId, ()> {
        let (_, start) = self.bump();
        let cond = self.parse_expr(false)?;
        let then_blk = self.parse_block()?;
        let mut end = then_blk.span;
        let else_expr = if self.eat(Tok::KwElse) {
            if self.peek() == Tok::KwIf {
                let elif = self.parse_if()?;
                end = self.ast.expr_span(elif);
                Some(elif)
            } else {
                let eblk = self.parse_block()?;
                end = eblk.span;
                Some(self.ast.alloc_expr(Expr::Block(eblk), end))
            }
        } else {
            None
        };
        Ok(self.ast.alloc_expr(Expr::If { cond, then_blk, else_expr }, start.merge(end)))
    }

    pub(crate) fn parse_match(&mut self) -> Result<ExprId, ()> {
        let (_, start) = self.bump();
        let scrutinee = self.parse_expr(false)?;
        self.expect_tok(Tok::LBrace, "'{' after match scrutinee")?;
        let mut arms = Vec::new();
        while self.peek() != Tok::RBrace && self.peek() != Tok::Eof {
            arms.push(self.parse_match_arm()?);
        }
        let end = self.expect_tok(Tok::RBrace, "'}'")?;
        Ok(self.ast.alloc_expr(Expr::Match { scrutinee, arms }, start.merge(end)))
    }

    fn parse_match_arm(&mut self) -> Result<MatchArm, ()> {
        let pat = self.parse_pattern()?;
        let pat_sp = match &pat {
            Pattern::Wildcard(s) | Pattern::Variant { span: s, .. } | Pattern::Int(_, s) | Pattern::Bool(_, s) => *s,
        };
        self.expect_tok(Tok::FatArrow, "'=>' in match arm")?;
        let is_block = matches!(self.peek(), Tok::LBrace | Tok::KwIf | Tok::KwMatch);
        let body = self.parse_expr(true)?;
        let arm = MatchArm { pat, body, span: pat_sp.merge(self.ast.expr_span(body)) };
        if !self.eat(Tok::Comma) && !is_block && self.peek() != Tok::RBrace {
            self.expect_tok(Tok::Comma, "',' after match arm")?;
        }
        Ok(arm)
    }
}
