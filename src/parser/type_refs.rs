// SPDX-License-Identifier: Apache-2.0

use crate::ast::*;
use crate::lexer::Tok;
use super::state::Parser;

impl<'a> Parser<'a> {
    pub(crate) fn parse_type(&mut self) -> Result<TypeRefId, ()> {
        let start = self.span();
        if self.eat(Tok::Amp) {
            let mutable = self.eat(Tok::KwMut);
            let inner = self.parse_type()?;
            let end = self.prev_span();
            Ok(self.ast.alloc_ty(TypeRef::Ref { mutable, inner }, start.merge(end)))
        } else if self.eat(Tok::LParen) {
            let end = self.expect_tok(Tok::RParen, "')' for unit type '()'")?;
            Ok(self.ast.alloc_ty(TypeRef::Unit, start.merge(end)))
        } else if self.eat(Tok::LBracket) {
            let elem = self.parse_type()?;
            let end = self.expect_tok(Tok::RBracket, "']' in slice type")?;
            Ok(self.ast.alloc_ty(TypeRef::Slice(elem), start.merge(end)))
        } else {
            let (sym, sp) = self.expect_ident("type name")?;
            if self.interner.resolve(sym) == "Fn" && self.peek() == Tok::LParen {
                return self.parse_fn_type(sp);
            }
            if self.eat(Tok::Lt) {
                let arg1 = self.parse_type()?;
                if self.eat(Tok::Comma) {
                    let arg2 = self.parse_type()?;
                    let end = self.expect_tok(Tok::Gt, "'>' in generic type")?;
                    Ok(self.ast.alloc_ty(TypeRef::Generic2 { base: sym, arg1, arg2 }, sp.merge(end)))
                } else {
                    let end = self.expect_tok(Tok::Gt, "'>' in generic type")?;
                    Ok(self.ast.alloc_ty(TypeRef::Generic { base: sym, arg: arg1 }, sp.merge(end)))
                }
            } else {
                Ok(self.ast.alloc_ty(TypeRef::Named(sym), sp))
            }
        }
    }
}
