// SPDX-License-Identifier: Apache-2.0

use crate::ast::{Ast, ModId, UiAstMeta};
use crate::intern::{Interner, Sym};
use crate::lexer::{Tok, TokenStream};
use crate::span::{Diagnostic, Span};
use super::ui_attrs::UiParserCtx;

#[derive(Copy, Clone, Default)]
pub(crate) struct ItemAttrs {
    pub(crate) copy: bool,
    pub(crate) json: bool,
    pub(crate) pure_fn: bool,
    pub(crate) test_fn: bool,
    pub(crate) export: bool,
    pub(crate) is_kernel: bool,
    pub(crate) repr_mode: u8,
    pub(crate) cap_mask: Option<u32>,
}

pub struct Parser<'a> {
    pub(crate) tokens: &'a TokenStream,
    pub(crate) interner: &'a Interner,
    pub(crate) mod_id: ModId,
    pub(crate) pos: usize,
    pub ast: Ast,
    pub diags: Vec<Diagnostic>,
    pub(crate) ui_ctx: UiParserCtx,
}

impl<'a> Parser<'a> {
    pub fn new(tokens: &'a TokenStream, interner: &'a Interner) -> Self {
        Self {
            tokens, interner, mod_id: ModId(0), pos: 0,
            ast: Ast::with_capacity(tokens.kinds.len()), diags: Vec::new(), ui_ctx: UiParserCtx::default(),
        }
    }

    pub fn parse_module_into(
        tokens: &'a TokenStream, interner: &'a Interner, mod_id: ModId, ast: &mut Ast,
    ) -> Result<(), Vec<Diagnostic>> {
        let mut ui_meta = UiAstMeta::default();
        Self::parse_module_with_ui(tokens, interner, mod_id, ast, &mut ui_meta)
    }

    pub fn parse_module_with_ui(
        tokens: &'a TokenStream, interner: &'a Interner, mod_id: ModId, ast: &mut Ast, ui_meta: &mut UiAstMeta,
    ) -> Result<(), Vec<Diagnostic>> {
        let mut p = Self {
            tokens, interner, mod_id, pos: 0,
            ast: std::mem::replace(ast, Ast::with_capacity(0)), diags: Vec::new(), ui_ctx: UiParserCtx::default(),
        };
        p.parse_items_loop();
        *ast = p.ast;
        ui_meta.extend_from(p.ui_ctx.meta);
        if p.diags.is_empty() { Ok(()) } else { Err(p.diags) }
    }

    #[inline]
    pub(crate) fn peek(&self) -> Tok {
        self.tokens.kinds[self.pos]
    }

    #[inline]
    pub(crate) fn peek_n(&self, n: usize) -> Tok {
        let idx = (self.pos + n).min(self.tokens.kinds.len() - 1);
        self.tokens.kinds[idx]
    }

    #[inline]
    pub(crate) fn span(&self) -> Span {
        self.tokens.spans[self.pos]
    }

    #[inline]
    pub(crate) fn prev_span(&self) -> Span {
        self.tokens.spans[self.pos.saturating_sub(1)]
    }

    #[inline]
    pub(crate) fn bump(&mut self) -> (Tok, Span) {
        let tok = self.tokens.kinds[self.pos];
        let sp = self.tokens.spans[self.pos];
        if tok != Tok::Eof {
            self.pos += 1;
        }
        (tok, sp)
    }

    pub(crate) fn eat(&mut self, expected: Tok) -> bool {
        if self.peek() == expected {
            self.bump();
            true
        } else {
            false
        }
    }

    pub(crate) fn expect_tok(&mut self, expected: Tok, desc: &str) -> Result<Span, ()> {
        if self.peek() == expected {
            Ok(self.bump().1)
        } else {
            self.diags.push(Diagnostic::error(
                "E0010",
                self.span(),
                format!("expected {}, found {:?}", desc, self.peek()),
            ));
            Err(())
        }
    }

    pub(crate) fn expect_ident(&mut self, desc: &str) -> Result<(Sym, Span), ()> {
        match self.peek() {
            Tok::Ident(sym) => {
                let (_, sp) = self.bump();
                Ok((sym, sp))
            }
            _ => {
                self.diags.push(Diagnostic::error(
                    "E0011",
                    self.span(),
                    format!("expected {}, found {:?}", desc, self.peek()),
                ));
                Err(())
            }
        }
    }

    pub fn parse_program(mut self) -> Result<Ast, Vec<Diagnostic>> {
        self.parse_items_loop();
        if self.diags.is_empty() {
            Ok(self.ast)
        } else {
            Err(self.diags)
        }
    }
}
