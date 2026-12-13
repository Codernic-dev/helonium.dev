// SPDX-License-Identifier: Apache-2.0

use crate::ast::{
    ModId, UiAstMeta, UiAtomicKind, UiComponentDecl, UiEffectPortDecl, UiExternDecl, UiExternMeta,
    UiStateMachineDecl,
};
use crate::intern::Sym;
use crate::lexer::Tok;
use crate::span::{Diagnostic, Span};
use super::state::Parser;

#[derive(Clone, Default)]
pub(crate) struct UiParserCtx {
    pub(crate) pending_component: Option<UiAtomicKind>,
    pub(crate) pending_state_machine: bool,
    pub(crate) pending_effect_port: bool,
    pub(crate) pending_extern: Option<UiExternMeta>,
    pub(crate) pending_cb: Option<(i64, i64, i64)>,
    pub(crate) meta: UiAstMeta,
}

impl UiParserCtx {
    pub(crate) fn clear_pending(&mut self) {
        self.pending_component = None;
        self.pending_state_machine = false;
        self.pending_effect_port = false;
        self.pending_extern = None;
        self.pending_cb = None;
    }
}

impl<'a> Parser<'a> {
    pub(crate) fn try_parse_ui_attr(&mut self, aname: &str, attr_sp: Span) -> Result<bool, ()> {
        match aname {
            "component" => { self.parse_component_attr()?; Ok(true) }
            "state_machine" => {
                self.ui_ctx.pending_state_machine = true;
                self.parse_no_arg_ui_attr(aname, attr_sp)?;
                Ok(true)
            }
            "effect_port" => {
                self.ui_ctx.pending_effect_port = true;
                self.parse_no_arg_ui_attr(aname, attr_sp)?;
                Ok(true)
            }
            "extern_component" => { self.parse_extern_component_attr(attr_sp)?; Ok(true) }
            "circuit_breaker" => { self.parse_circuit_breaker_attr()?; Ok(true) }
            _ => Ok(false),
        }
    }

    pub(crate) fn parse_component_attr(&mut self) -> Result<(), ()> {
        self.expect_tok(Tok::LParen, "'(' after 'component'")?;
        let (sym, sp) = self.expect_ident("atomic level (atom, molecule, organism, template, page)")?;
        let level = match self.interner.resolve(sym) {
            "atom" => Some(UiAtomicKind::Atom),
            "molecule" => Some(UiAtomicKind::Molecule),
            "organism" => Some(UiAtomicKind::Organism),
            "template" => Some(UiAtomicKind::Template),
            "page" => Some(UiAtomicKind::Page),
            other => {
                self.diags.push(Diagnostic::error(
                    "E0021",
                    sp,
                    format!("unknown component level `{other}` (expected: atom, molecule, organism, template, page)"),
                ));
                None
            }
        };
        self.ui_ctx.pending_component = level;
        self.expect_tok(Tok::RParen, "')' after component level")?;
        Ok(())
    }

    pub(crate) fn parse_no_arg_ui_attr(&mut self, aname: &str, sp: Span) -> Result<(), ()> {
        if self.peek() == Tok::LParen {
            self.diags.push(Diagnostic::error(
                "E0023",
                sp,
                format!("attribute `{aname}` does not accept arguments"),
            ));
            self.eat(Tok::LParen);
            while self.peek() != Tok::RParen && self.peek() != Tok::Eof { self.bump(); }
            let _ = self.eat(Tok::RParen);
        }
        Ok(())
    }

    pub(crate) fn parse_extern_component_attr(&mut self, attr_sp: Span) -> Result<(), ()> {
        self.expect_tok(Tok::LParen, "'(' after 'extern_component'")?;
        let (mut pkg, mut symbol) = (None, None);
        while self.peek() != Tok::RParen && self.peek() != Tok::Eof {
            let (k_sym, k_sp) = self.expect_ident("`pkg` or `symbol`")?;
            let key = self.interner.resolve(k_sym);
            self.expect_tok(Tok::Eq, "'='")?;
            let val = self.expect_str_sym("string literal")?;
            if key == "pkg" { pkg = Some(val); }
            else if key == "symbol" { symbol = Some(val); }
            else {
                self.diags.push(Diagnostic::error("E0022", k_sp, format!("unknown key `{key}`")));
            }
            if !self.eat(Tok::Comma) { break; }
        }
        self.expect_tok(Tok::RParen, "')' after extern_component")?;
        if let (Some(p), Some(s)) = (pkg, symbol) {
            self.ui_ctx.pending_extern = Some(UiExternMeta { pkg: p, symbol: s });
        } else {
            self.diags.push(Diagnostic::error("E0022", attr_sp, "`#[extern_component(...)]` requires `pkg` and `symbol`"));
        }
        Ok(())
    }

    fn expect_str_sym(&mut self, desc: &str) -> Result<Sym, ()> {
        if let Tok::Str(sym) = self.peek() { self.bump(); return Ok(sym); }
        self.diags.push(Diagnostic::error("E0022", self.span(), format!("expected {desc}")));
        Err(())
    }

    pub(crate) fn record_ui_fn(&mut self, fn_idx: usize, mod_id: ModId, name: Sym, span: Span) {
        if let Some(atomic_kind) = self.ui_ctx.pending_component {
            self.ui_ctx.meta.components.push(UiComponentDecl { mod_id, fn_idx, name, span, atomic_kind });
        }
    }

    pub(crate) fn record_ui_struct(&mut self, mod_id: ModId, name: Sym, span: Span) {
        if self.ui_ctx.pending_state_machine {
            self.ui_ctx.meta.state_machines.push(UiStateMachineDecl { mod_id, name, span, is_enum: false });
        }
        if let Some(ext) = self.ui_ctx.pending_extern {
            self.ui_ctx.meta.externs.push(UiExternDecl { mod_id, name, span, pkg: ext.pkg, symbol: ext.symbol });
        }
    }

    pub(crate) fn record_ui_enum(&mut self, mod_id: ModId, name: Sym, span: Span) {
        if self.ui_ctx.pending_state_machine {
            self.ui_ctx.meta.state_machines.push(UiStateMachineDecl { mod_id, name, span, is_enum: true });
        }
    }

    fn parse_circuit_breaker_attr(&mut self) -> Result<(), ()> {
        self.expect_tok(Tok::LParen, "'(' after 'circuit_breaker'")?;
        let (mut retries, mut backoff, mut timeout) = (3i64, 250i64, 5000i64);
        while self.peek() != Tok::RParen && self.peek() != Tok::Eof {
            let (k_sym, _) = self.expect_ident("`max_retries`, `backoff_ms`, or `timeout_ms`")?;
            let key = self.interner.resolve(k_sym);
            self.expect_tok(Tok::Eq, "'='")?;
            if let Tok::Int(v) = self.peek() {
                self.bump();
                match key { "max_retries" => retries = v, "backoff_ms" => backoff = v, "timeout_ms" => timeout = v, _ => {} }
            } else {
                self.diags.push(Diagnostic::error("E0022", self.span(), "expected integer literal"));
                return Err(());
            }
            if !self.eat(Tok::Comma) { break; }
        }
        self.expect_tok(Tok::RParen, "')' after circuit_breaker")?;
        self.ui_ctx.pending_cb = Some((retries, backoff, timeout));
        Ok(())
    }

    pub(crate) fn record_ui_port(&mut self, port_idx: usize, mod_id: ModId, name: Sym, span: Span) {
        if self.ui_ctx.pending_effect_port {
            self.ui_ctx.meta.effect_ports.push(UiEffectPortDecl {
                mod_id, port_idx, name, span, circuit_breaker: self.ui_ctx.pending_cb,
            });
        }
    }
}
