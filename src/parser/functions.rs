// SPDX-License-Identifier: Apache-2.0

use crate::ast::{Block, ExprId, FnDecl, ModId, Param, TypeRef, TypeRefId};
use crate::intern::Sym;
use crate::lexer::Tok;
use crate::span::Span;
use super::state::{ItemAttrs, Parser};

type FnDeclMeta = (ModId, bool, ItemAttrs, Option<Sym>, Option<Sym>, bool, Sym, Span);
type FnDeclContracts = (Option<ExprId>, Option<ExprId>, Block, Span, (u32, u32));

impl<'a> Parser<'a> {
    pub(crate) fn parse_fn(
        &mut self,
        is_pub: bool,
        attrs: ItemAttrs,
        impl_target: Option<Sym>,
        impl_port: Option<Sym>,
    ) -> Result<FnDecl, ()> {
        let (_, start) = self.bump(); // fn
        let (name, name_span) = self.expect_ident("function name")?;
        let type_params = self.parse_opt_type_params()?;
        self.expect_tok(Tok::LParen, "'('")?;
        let (params, has_self) = self.parse_fn_params(impl_target)?;
        self.expect_tok(Tok::RParen, "')'")?;
        let ret_ty = if self.eat(Tok::Arrow) { Some(self.parse_type()?) } else { None };
        let expr_start = self.ast.exprs.len() as u32;
        let (requires, ensures) = self.parse_contracts()?;
        let body = self.parse_block()?;
        let expr_end = self.ast.exprs.len() as u32;
        let meta = (self.mod_id, is_pub, attrs, impl_target, impl_port, has_self, name, name_span);
        let contracts = (requires, ensures, body, start.merge(self.prev_span()), (expr_start, expr_end));
        let mut fd = Self::build_fn_decl(meta, params, ret_ty, contracts);
        fd.type_params = type_params;
        Ok(fd)
    }

    fn build_fn_decl(
        meta: FnDeclMeta,
        params: Vec<Param>,
        ret_ty: Option<TypeRefId>,
        contracts: FnDeclContracts,
    ) -> FnDecl {
        FnDecl {
            mod_id: meta.0,
            is_pub: meta.1,
            is_pure: meta.2.pure_fn,
            is_test: meta.2.test_fn,
            is_export: meta.2.export,
            is_extern_c: false,
            is_kernel: meta.2.is_kernel,
            cap_mask: meta.2.cap_mask,
            impl_target: meta.3,
            impl_port: meta.4,
            has_self: meta.5,
            type_params: Vec::new(),
            name: meta.6,
            name_span: meta.7,
            params,
            ret_ty,
            requires: contracts.0,
            ensures: contracts.1,
            body: contracts.2,
            span: contracts.3,
            expr_range: contracts.4,
        }
    }

    fn parse_fn_params(&mut self, impl_target: Option<Sym>) -> Result<(Vec<Param>, bool), ()> {
        let mut params = Vec::new();
        let mut has_self = false;

        while self.peek() != Tok::RParen && self.peek() != Tok::Eof {
            if let Some(owner) = impl_target {
                if params.is_empty() && self.try_parse_self_receiver(owner, &mut params, &mut has_self) {
                    if !self.eat(Tok::Comma) {
                        break;
                    }
                    continue;
                }
            }
            params.push(self.parse_normal_param()?);
            if !self.eat(Tok::Comma) {
                break;
            }
        }
        Ok((params, has_self))
    }

    fn try_parse_self_receiver(
        &mut self,
        owner_sym: Sym,
        params: &mut Vec<Param>,
        has_self: &mut bool,
    ) -> bool {
        let pstart = self.span();
        if self.peek() == Tok::Amp {
            let is_ref = match self.peek_n(1) {
                Tok::Ident(s) => s == self.interner.kw.sym_self,
                Tok::KwMut => matches!(self.peek_n(2), Tok::Ident(s) if s == self.interner.kw.sym_self),
                _ => false,
            };
            if is_ref {
                self.bump(); // '&'
                let ref_mut = self.eat(Tok::KwMut);
                let (_, self_sp) = self.bump(); // 'self'
                let sp = pstart.merge(self_sp);
                let base_tr = self.ast.alloc_ty(TypeRef::Named(owner_sym), sp);
                let ref_tr = self.ast.alloc_ty(TypeRef::Ref { mutable: ref_mut, inner: base_tr }, sp);
                *has_self = true;
                params.push(Param { name: self.interner.kw.sym_self, mutable: false, ty: ref_tr, span: sp });
                return true;
            }
        }
        self.try_parse_val_self(pstart, owner_sym, params, has_self)
    }

    fn try_parse_val_self(
        &mut self,
        pstart: Span,
        owner_sym: Sym,
        params: &mut Vec<Param>,
        has_self: &mut bool,
    ) -> bool {
        let is_val = match self.peek() {
            Tok::Ident(s) if s == self.interner.kw.sym_self && self.peek_n(1) != Tok::Colon => true,
            Tok::KwMut => matches!(self.peek_n(1), Tok::Ident(s) if s == self.interner.kw.sym_self && self.peek_n(2) != Tok::Colon),
            _ => false,
        };
        if is_val {
            let val_mut = self.eat(Tok::KwMut);
            let (_, self_sp) = self.bump(); // 'self'
            let sp = pstart.merge(self_sp);
            let base_tr = self.ast.alloc_ty(TypeRef::Named(owner_sym), sp);
            *has_self = true;
            params.push(Param { name: self.interner.kw.sym_self, mutable: val_mut, ty: base_tr, span: sp });
            return true;
        }
        false
    }

    fn parse_normal_param(&mut self) -> Result<Param, ()> {
        let pstart = self.span();
        let mutable = self.eat(Tok::KwMut);
        let (pname, _) = self.expect_ident("parameter name")?;
        self.expect_tok(Tok::Colon, "':'")?;
        let pty = self.parse_type()?;
        let pend = self.prev_span();
        Ok(Param {
            name: pname,
            mutable,
            ty: pty,
            span: pstart.merge(pend),
        })
    }
}
