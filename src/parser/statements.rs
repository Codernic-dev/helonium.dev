// SPDX-License-Identifier: Apache-2.0

use crate::ast::{AssignOp, Block, ExprId, Stmt, StmtId};
use crate::lexer::Tok;
use super::state::Parser;

impl<'a> Parser<'a> {
    pub(crate) fn parse_block(&mut self) -> Result<Block, ()> {
        let start = self.expect_tok(Tok::LBrace, "'{'")?;
        let mut stmts = Vec::new();
        let mut tail = None;

        while self.peek() != Tok::RBrace && self.peek() != Tok::Eof {
            match self.peek() {
                Tok::Semi => {
                    self.bump();
                }
                Tok::KwLet => self.parse_stmt_let(&mut stmts)?,
                Tok::KwWhile => self.parse_stmt_while(&mut stmts)?,
                Tok::KwLoop => self.parse_stmt_loop(&mut stmts)?,
                Tok::KwBreak => self.parse_stmt_break(&mut stmts)?,
                Tok::KwContinue => self.parse_stmt_continue(&mut stmts)?,
                Tok::KwReturn => self.parse_stmt_return(&mut stmts)?,
                _ => {
                    if self.parse_stmt_expr_or_assign(&mut stmts, &mut tail)? {
                        break;
                    }
                }
            }
        }

        let end = self.expect_tok(Tok::RBrace, "'}'")?;
        Ok(Block { stmts, tail, span: start.merge(end) })
    }

    fn parse_stmt_let(&mut self, stmts: &mut Vec<StmtId>) -> Result<(), ()> {
        let (_, lstart) = self.bump();
        let mutable = self.eat(Tok::KwMut);
        let (name, name_span) = self.expect_ident("variable name")?;
        let ty = if self.eat(Tok::Colon) { Some(self.parse_type()?) } else { None };
        self.expect_tok(Tok::Eq, "'=' in let binding")?;
        let init = self.parse_expr(true)?;
        let end = self.expect_tok(Tok::Semi, "';' after let statement")?;
        stmts.push(self.ast.alloc_stmt(Stmt::Let { name, name_span, mutable, ty, init }, lstart.merge(end)));
        Ok(())
    }

    fn parse_stmt_while(&mut self, stmts: &mut Vec<StmtId>) -> Result<(), ()> {
        let (_, wstart) = self.bump();
        let cond = self.parse_expr(false)?;
        let body = self.parse_block()?;
        let sp = wstart.merge(body.span);
        stmts.push(self.ast.alloc_stmt(Stmt::While { cond, body }, sp));
        Ok(())
    }

    fn parse_stmt_loop(&mut self, stmts: &mut Vec<StmtId>) -> Result<(), ()> {
        let (_, lstart) = self.bump();
        let body = self.parse_block()?;
        let sp = lstart.merge(body.span);
        stmts.push(self.ast.alloc_stmt(Stmt::Loop { body }, sp));
        Ok(())
    }

    fn parse_stmt_break(&mut self, stmts: &mut Vec<StmtId>) -> Result<(), ()> {
        let (_, bstart) = self.bump();
        let end = self.expect_tok(Tok::Semi, "';' after 'break'")?;
        stmts.push(self.ast.alloc_stmt(Stmt::Break, bstart.merge(end)));
        Ok(())
    }

    fn parse_stmt_continue(&mut self, stmts: &mut Vec<StmtId>) -> Result<(), ()> {
        let (_, cstart) = self.bump();
        let end = self.expect_tok(Tok::Semi, "';' after 'continue'")?;
        stmts.push(self.ast.alloc_stmt(Stmt::Continue, cstart.merge(end)));
        Ok(())
    }

    fn parse_stmt_return(&mut self, stmts: &mut Vec<StmtId>) -> Result<(), ()> {
        let (_, rstart) = self.bump();
        if self.eat(Tok::Semi) {
            let end = self.prev_span();
            stmts.push(self.ast.alloc_stmt(Stmt::Return(None), rstart.merge(end)));
        } else if self.peek() == Tok::RBrace {
            stmts.push(self.ast.alloc_stmt(Stmt::Return(None), rstart));
        } else {
            let val = self.parse_expr(true)?;
            let end = if self.eat(Tok::Semi) { self.prev_span() } else { self.ast.expr_span(val) };
            stmts.push(self.ast.alloc_stmt(Stmt::Return(Some(val)), rstart.merge(end)));
        }
        Ok(())
    }

    fn parse_stmt_expr_or_assign(
        &mut self,
        stmts: &mut Vec<StmtId>,
        tail: &mut Option<ExprId>,
    ) -> Result<bool, ()> {
        let starts_with_block = matches!(self.peek(), Tok::KwIf | Tok::KwMatch | Tok::LBrace);
        let expr = self.parse_expr(true)?;
        let expr_sp = self.ast.expr_span(expr);

        let assign_op = match self.peek() {
            Tok::Eq => Some(AssignOp::Assign),
            Tok::PlusEq => Some(AssignOp::AddAssign),
            Tok::MinusEq => Some(AssignOp::SubAssign),
            Tok::StarEq => Some(AssignOp::MulAssign),
            Tok::SlashEq => Some(AssignOp::DivAssign),
            _ => None,
        };

        if let Some(op) = assign_op {
            self.bump();
            let rhs = self.parse_expr(true)?;
            let end = self.expect_tok(Tok::Semi, "';' after assignment")?;
            stmts.push(self.ast.alloc_stmt(Stmt::Assign { target: expr, op, value: rhs }, expr_sp.merge(end)));
        } else if self.eat(Tok::Semi) {
            let end = self.prev_span();
            stmts.push(self.ast.alloc_stmt(Stmt::Expr(expr), expr_sp.merge(end)));
        } else if self.peek() == Tok::RBrace {
            *tail = Some(expr);
            return Ok(true);
        } else if starts_with_block {
            stmts.push(self.ast.alloc_stmt(Stmt::Expr(expr), expr_sp));
        } else {
            self.expect_tok(Tok::Semi, "';' or '}' after expression")?;
        }
        Ok(false)
    }
}
