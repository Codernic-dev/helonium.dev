// SPDX-License-Identifier: Apache-2.0

use crate::ast::*;
use crate::intern::Sym;
use crate::lexer::Tok;
use crate::span::Diagnostic;
use super::state::{ItemAttrs, Parser};

impl<'a> Parser<'a> {
    pub(crate) fn parse_opt_type_params(&mut self) -> Result<Vec<Sym>, ()> {
        let mut params = Vec::new();
        if self.eat(Tok::Lt) {
            while self.peek() != Tok::Gt && self.peek() != Tok::Eof {
                let (sym, _) = self.expect_ident("type parameter name")?;
                params.push(sym);
                if !self.eat(Tok::Comma) {
                    break;
                }
            }
            self.expect_tok(Tok::Gt, "'>' after type parameters")?;
        }
        Ok(params)
    }

    pub(crate) fn parse_struct(&mut self, is_pub: bool, is_service: bool, attrs: ItemAttrs) -> Result<StructDecl, ()> {
        let (_, start) = self.bump();
        let (name, name_span) = self.expect_ident(if is_service { "service name" } else { "struct name" })?;
        let type_params = self.parse_opt_type_params()?;
        self.expect_tok(Tok::LBrace, "'{'")?;
        let mut fields = Vec::new();
        while self.peek() != Tok::RBrace && self.peek() != Tok::Eof {
            fields.push(self.parse_struct_field()?);
            if !self.eat(Tok::Comma) && !self.eat(Tok::Semi) {
                break;
            }
        }
        let end = self.expect_tok(Tok::RBrace, "'}'")?;
        Ok(StructDecl { mod_id: self.mod_id, is_pub, is_service, is_mock_for: None, type_params,
            name, name_span, derive_copy: attrs.copy, derive_json: attrs.json, repr_c: (attrs.repr_mode & 1) != 0, repr_packed: (attrs.repr_mode & 2) != 0, fields, span: start.merge(end) })
    }

    fn parse_struct_field(&mut self) -> Result<StructFieldDecl, ()> {
        let fstart = self.span();
        let f_pub = self.eat(Tok::KwPub);
        let is_inject = matches!(self.peek(), Tok::Ident(s) if s == self.interner.kw.kw_inject && matches!(self.peek_n(1), Tok::Ident(_)));
        if is_inject {
            self.bump();
        }
        let (fname, _) = self.expect_ident("field name")?;
        self.expect_tok(Tok::Colon, "':'")?;
        let fty = self.parse_type()?;
        Ok(StructFieldDecl { is_pub: f_pub, is_inject, name: fname, ty: fty, span: fstart.merge(self.prev_span()) })
    }

    pub(crate) fn parse_enum(&mut self, is_pub: bool, derive_copy: bool) -> Result<EnumDecl, ()> {
        let (_, start) = self.bump();
        let (name, name_span) = self.expect_ident("enum name")?;
        let type_params = self.parse_opt_type_params()?;
        self.expect_tok(Tok::LBrace, "'{'")?;
        let mut variants = Vec::new();
        while self.peek() != Tok::RBrace && self.peek() != Tok::Eof {
            let (vname, vstart) = self.expect_ident("variant name")?;
            let payload = if self.eat(Tok::LParen) { let pty = self.parse_type()?; self.expect_tok(Tok::RParen, "')'")?; Some(pty) } else { None };
            variants.push(EnumVariantDecl { name: vname, payload, span: vstart.merge(self.prev_span()) });
            if !self.eat(Tok::Comma) { break; }
        }
        let end = self.expect_tok(Tok::RBrace, "'}'")?;
        Ok(EnumDecl {
            mod_id: self.mod_id,
            is_pub,
            type_params,
            name,
            name_span,
            derive_copy,
            variants,
            span: start.merge(end),
        })
    }

    pub(crate) fn parse_port(&mut self, is_pub: bool) -> Result<PortDecl, ()> {
        let (_, start) = self.bump();
        let (name, name_span) = self.expect_ident("port name")?;
        self.expect_tok(Tok::LBrace, "'{' after port name")?;
        let mut methods = Vec::new();
        while self.peek() != Tok::RBrace && self.peek() != Tok::Eof { methods.push(self.parse_port_method()?); }
        let end = self.expect_tok(Tok::RBrace, "'}'")?;
        Ok(PortDecl { mod_id: self.mod_id, is_pub, name, name_span, methods, span: start.merge(end) })
    }

    fn parse_port_method(&mut self) -> Result<PortMethodSig, ()> {
        let _ = self.eat(Tok::KwPub);
        let mstart = self.expect_tok(Tok::KwFn, "`fn` in `port` block")?;
        let (mname, mname_span) = self.expect_ident("port method name")?;
        self.expect_tok(Tok::LParen, "'('")?;
        self.expect_tok(Tok::Amp, "`&self` or `&mut self` in port method")?;
        let mut_self = self.eat(Tok::KwMut);
        let (self_sym, self_sp) = self.expect_ident("`self`")?;
        if self_sym != self.interner.kw.sym_self {
            self.diags.push(Diagnostic::error("E0016", self_sp, "port methods must begin with `&self` or `&mut self`"));
        }
        let _ = self.eat(Tok::Comma);
        let mut params = Vec::new();
        while self.peek() != Tok::RParen && self.peek() != Tok::Eof {
            let pstart = self.span();
            let mutable = self.eat(Tok::KwMut);
            let (pname, _) = self.expect_ident("parameter name")?;
            self.expect_tok(Tok::Colon, "':'")?;
            let ty = self.parse_type()?;
            params.push(Param { name: pname, mutable, ty, span: pstart.merge(self.prev_span()) });
            if !self.eat(Tok::Comma) { break; }
        }
        self.expect_tok(Tok::RParen, "')'")?;
        let ret_ty = if self.eat(Tok::Arrow) { Some(self.parse_type()?) } else { None };
        let (requires, ensures) = self.parse_contracts()?;
        let mend = self.expect_tok(Tok::Semi, "';' after port method signature")?;
        Ok(PortMethodSig { name: mname, name_span: mname_span, mut_self, params, ret_ty, requires, ensures, span: mstart.merge(mend) })
    }

    pub(crate) fn parse_mock(&mut self, is_pub: bool, attrs: ItemAttrs) -> Result<(), ()> {
        let (_, start) = self.bump();
        let (mock_name, name_span) = self.expect_ident("mock name")?;
        self.expect_tok(Tok::KwFor, "`for` in `mock <Name> for <Port>`")?;
        let (port_name, _) = self.expect_ident("port name after `for`")?;
        self.expect_tok(Tok::LBrace, "'{'")?;
        let mut fields = Vec::new();
        let mut methods = Vec::new();
        while self.peek() != Tok::RBrace && self.peek() != Tok::Eof {
            self.parse_mock_member(mock_name, port_name, is_pub, &mut fields, &mut methods)?;
        }
        let end = self.expect_tok(Tok::RBrace, "'}'")?;
        self.ast.structs.push(StructDecl {
            mod_id: self.mod_id,
            is_pub,
            is_service: false,
            is_mock_for: Some(port_name),
            type_params: Vec::new(),
            name: mock_name,
            name_span,
            derive_copy: attrs.copy,
            derive_json: attrs.json,
            repr_c: (attrs.repr_mode & 1) != 0,
            repr_packed: (attrs.repr_mode & 2) != 0,
            fields,
            span: start.merge(end),
        });
        self.ast.funcs.extend(methods);
        Ok(())
    }

    fn parse_mock_member(
        &mut self,
        mock_name: Sym,
        port_name: Sym,
        is_pub: bool,
        fields: &mut Vec<StructFieldDecl>,
        methods: &mut Vec<FnDecl>,
    ) -> Result<(), ()> {
        let m_attrs = self.parse_attributes()?;
        let member_pub = self.eat(Tok::KwPub);
        if self.peek() == Tok::KwFn {
            let f = self.parse_fn(true, m_attrs, Some(mock_name), Some(port_name))?;
            methods.push(f);
        } else {
            let fstart = self.span();
            let (fname, _) = self.expect_ident("mock state field or `fn`")?;
            self.expect_tok(Tok::Colon, "':'")?;
            let fty = self.parse_type()?;
            let fend = self.prev_span();
            fields.push(StructFieldDecl {
                is_pub: member_pub || is_pub,
                is_inject: false,
                name: fname,
                ty: fty,
                span: fstart.merge(fend),
            });
            let _ = self.eat(Tok::Comma) || self.eat(Tok::Semi);
        }
        Ok(())
    }
}
