// SPDX-License-Identifier: Apache-2.0

use crate::ast::*;
use crate::lexer::Tok;
use crate::span::{Diagnostic, Span};
use super::state::{ItemAttrs, Parser};

impl<'a> Parser<'a> {
    pub(crate) fn parse_items_loop(&mut self) {
        while self.peek() != Tok::Eof {
            if self.parse_item().is_err() {
                self.bump();
                while !matches!(self.peek(), Tok::KwPub | Tok::KwMod | Tok::KwUse | Tok::KwFn | Tok::KwImpl | Tok::KwStruct | Tok::KwEnum | Tok::Hash | Tok::Eof) { self.bump(); }
            }
        }
    }

    pub(crate) fn parse_item(&mut self) -> Result<(), ()> {
        let attrs = self.parse_attributes()?;
        if self.eat(Tok::Semi) || self.peek() == Tok::Eof {
            return Ok(());
        }
        let is_pub = self.eat(Tok::KwPub);
        if let Tok::Ident(sym) = self.peek() {
            if sym == self.interner.kw.kw_extern {
                return self.parse_extern_decl(is_pub);
            }
        }
        self.parse_item_dispatch(is_pub, attrs)
    }

    fn parse_item_dispatch(&mut self, is_pub: bool, attrs: ItemAttrs) -> Result<(), ()> {
        match self.peek() {
            Tok::KwMod => self.parse_mod_decl(is_pub),
            Tok::KwUse => self.parse_use_decl(is_pub),
            Tok::KwFn => {
                let f = self.parse_fn(is_pub, attrs, None, None)?;
                let idx = self.ast.funcs.len();
                self.record_ui_fn(idx, f.mod_id, f.name, f.name_span);
                self.ast.funcs.push(f);
                Ok(())
            }
            Tok::KwImpl => self.parse_impl_decl(is_pub, attrs),
            Tok::KwStruct => {
                let s = self.parse_struct(is_pub, false, attrs)?;
                self.record_ui_struct(s.mod_id, s.name, s.name_span);
                self.ast.structs.push(s);
                Ok(())
            }
            Tok::KwEnum => {
                let e = self.parse_enum(is_pub, attrs.copy)?;
                self.record_ui_enum(e.mod_id, e.name, e.name_span);
                self.ast.enums.push(e);
                Ok(())
            }
            Tok::Ident(sym) => self.parse_ident_item_dispatch(sym, is_pub, attrs),
            _ => {
                self.diags.push(Diagnostic::error("E0015", self.span(), "expected top-level item"));
                Err(())
            }
        }
    }

    fn parse_ident_item_dispatch(&mut self, sym: crate::intern::Sym, is_pub: bool, attrs: ItemAttrs) -> Result<(), ()> {
        if sym == self.interner.kw.kw_port {
            let p = self.parse_port(is_pub)?;
            let idx = self.ast.ports.len();
            self.record_ui_port(idx, p.mod_id, p.name, p.name_span);
            self.ast.ports.push(p);
            Ok(())
        } else if sym == self.interner.kw.kw_service {
            let s = self.parse_struct(is_pub, true, attrs)?;
            self.ast.structs.push(s);
            Ok(())
        } else if sym == self.interner.kw.kw_mock {
            self.parse_mock(is_pub, attrs)
        } else {
            self.diags.push(Diagnostic::error("E0015", self.span(), "expected top-level item"));
            Err(())
        }
    }

    fn parse_mod_decl(&mut self, is_pub: bool) -> Result<(), ()> {
        let (_, mstart) = self.bump();
        let (name, _) = self.expect_ident("module name after `mod`")?;
        let mend = self.expect_tok(Tok::Semi, "';' after `mod <name>`")?;
        self.ast.mods.push(ModDecl { mod_id: self.mod_id, is_pub, name, span: mstart.merge(mend) });
        Ok(())
    }

    fn parse_use_decl(&mut self, is_pub: bool) -> Result<(), ()> {
        let (_, ustart) = self.bump();
        let mut path = Vec::new();
        let mut is_glob = false;
        let (first, _) = self.expect_ident("module name in `use`")?;
        path.push(first);
        while self.eat(Tok::ColonColon) {
            if self.eat(Tok::Star) {
                is_glob = true;
                break;
            }
            let (seg, _) = self.expect_ident("path segment in `use`")?;
            path.push(seg);
        }
        let uend = self.expect_tok(Tok::Semi, "';' after `use` path")?;
        self.ast.uses.push(UseDecl { mod_id: self.mod_id, is_pub, path, is_glob, span: ustart.merge(uend) });
        Ok(())
    }

    fn parse_impl_decl(&mut self, is_pub: bool, attrs: ItemAttrs) -> Result<(), ()> {
        self.bump();
        let impl_tp = self.parse_opt_type_params()?;
        let (first_sym, _) = self.expect_ident("type or port name after 'impl'")?;
        let mut target_tp = self.parse_opt_type_params()?;
        let (impl_port, target_ty) = if self.eat(Tok::KwFor) {
            let (tty, _) = self.expect_ident("target struct name after 'for'")?;
            target_tp = self.parse_opt_type_params()?;
            (Some(first_sym), tty)
        } else {
            (None, first_sym)
        };
        let block_tp = if target_tp.is_empty() { impl_tp } else { target_tp };
        self.expect_tok(Tok::LBrace, "'{' after impl target")?;
        while self.peek() != Tok::RBrace && self.peek() != Tok::Eof {
            let mut m_attrs = self.parse_attributes()?;
            if m_attrs.cap_mask.is_none() {
                m_attrs.cap_mask = attrs.cap_mask;
            }
            let m_pub = self.eat(Tok::KwPub) || is_pub || impl_port.is_some();
            if self.peek() == Tok::KwFn {
                let mut f = self.parse_fn(m_pub, m_attrs, Some(target_ty), impl_port)?;
                if !block_tp.is_empty() {
                    let mut merged = block_tp.clone();
                    for tp in f.type_params {
                        if !merged.contains(&tp) { merged.push(tp); }
                    }
                    f.type_params = merged;
                }
                self.ast.funcs.push(f);
            } else {
                self.diags.push(Diagnostic::error(
                    "E0015",
                    self.span(),
                    "expected `fn` inside `impl` block",
                ));
                return Err(());
            }
        }
        self.expect_tok(Tok::RBrace, "'}'")?;
        Ok(())
    }

    pub(crate) fn parse_extern_decl(&mut self, is_pub: bool) -> Result<(), ()> {
        let start = self.span();
        self.bump();
        if let Tok::Str(_) = self.peek() {
            self.bump();
        }
        if self.eat(Tok::LBrace) {
            while self.peek() != Tok::RBrace && self.peek() != Tok::Eof {
                let inner_pub = self.eat(Tok::KwPub) || is_pub;
                let fstart = self.span();
                self.parse_extern_fn_sig(inner_pub, fstart)?;
            }
            self.expect_tok(Tok::RBrace, "'}' after extern block")?;
            Ok(())
        } else {
            self.parse_extern_fn_sig(is_pub, start)
        }
    }

    fn parse_extern_fn_sig(&mut self, is_pub: bool, start: Span) -> Result<(), ()> {
        self.expect_tok(Tok::KwFn, "'fn'")?;
        let (name, name_span) = self.expect_ident("extern fn name")?;
        self.expect_tok(Tok::LParen, "'('")?;
        let mut params = Vec::new();
        while self.peek() != Tok::RParen && self.peek() != Tok::Eof {
            let pmut = self.eat(Tok::KwMut);
            let (pname, pstart) = self.expect_ident("parameter name")?;
            self.expect_tok(Tok::Colon, "':'")?;
            let pty = self.parse_type()?;
            let pend = self.prev_span();
            params.push(Param { name: pname, mutable: pmut, ty: pty, span: pstart.merge(pend) });
            if !self.eat(Tok::Comma) { break; }
        }
        self.expect_tok(Tok::RParen, "')'")?;
        let ret_ty = if self.eat(Tok::Arrow) { Some(self.parse_type()?) } else { None };
        let end_sp = self.expect_tok(Tok::Semi, "';' after extern fn declaration")?;
        let expr_len = self.ast.exprs.len() as u32;
        let body = Block { stmts: Vec::new(), tail: None, span: name_span };
        self.ast.funcs.push(FnDecl {
            mod_id: self.mod_id, is_pub, is_pure: false, is_test: false, is_export: false,
            is_extern_c: true, is_kernel: false, cap_mask: None, impl_target: None, impl_port: None, has_self: false,
            type_params: Vec::new(), name, name_span, params, ret_ty, requires: None, ensures: None, body,
            span: start.merge(end_sp), expr_range: (expr_len, expr_len),
        });
        Ok(())
    }
}
