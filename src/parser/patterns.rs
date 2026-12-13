// SPDX-License-Identifier: Apache-2.0

use super::state::Parser;
use crate::ast::Pattern;
use crate::intern::Sym;
use crate::lexer::Tok;
use crate::span::{Diagnostic, Span};

impl<'a> Parser<'a> {
    pub(crate) fn parse_pattern(&mut self) -> Result<Pattern, ()> {
        match self.peek() {
            Tok::KwTrue => Ok(Pattern::Bool(true, self.bump().1)),
            Tok::KwFalse => Ok(Pattern::Bool(false, self.bump().1)),
            Tok::Int(v) => Ok(Pattern::Int(v, self.bump().1)),
            Tok::Minus => {
                let (_, start) = self.bump();
                self.parse_neg_pattern(start)
            }
            Tok::Ident(sym) => {
                let (_, start) = self.bump();
                self.parse_ident_pattern(sym, start)
            }
            _ => {
                self.diags.push(Diagnostic::error(
                    "E0018",
                    self.span(),
                    format!("expected pattern in match arm, found {:?}", self.peek()),
                ));
                Err(())
            }
        }
    }

    fn parse_neg_pattern(&mut self, start: Span) -> Result<Pattern, ()> {
        if let Tok::Int(v) = self.peek() {
            let (_, end) = self.bump();
            Ok(Pattern::Int(-v, start.merge(end)))
        } else {
            self.diags.push(Diagnostic::error(
                "E0017",
                self.span(),
                "expected integer literal after '-' in pattern",
            ));
            Err(())
        }
    }

    fn parse_ident_pattern(&mut self, sym: Sym, start: Span) -> Result<Pattern, ()> {
        if sym == self.interner.kw.wildcard && self.peek() != Tok::ColonColon {
            return Ok(Pattern::Wildcard(start));
        }
        self.expect_tok(Tok::ColonColon, "'::' in enum pattern (or '_' for wildcard)")?;
        let (variant, vsp) = self.expect_ident("enum variant in pattern")?;
        let mut end = vsp;
        let binding = if self.eat(Tok::LParen) {
            let (b, _) = self.expect_ident("binding identifier in pattern")?;
            end = self.expect_tok(Tok::RParen, "')'")?;
            Some(b)
        } else {
            None
        };
        Ok(Pattern::Variant {
            enum_name: sym,
            variant,
            binding,
            span: start.merge(end),
        })
    }
}
