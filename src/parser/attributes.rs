// SPDX-License-Identifier: Apache-2.0

use crate::lexer::Tok;
use crate::span::{Diagnostic, Span};
use super::state::{ItemAttrs, Parser};

impl<'a> Parser<'a> {
    pub(crate) fn parse_derive_attr(&mut self, d: &mut ItemAttrs) -> Result<(), ()> {
        self.expect_tok(Tok::LParen, "'(' after 'derive'")?;
        while self.peek() != Tok::RParen && self.peek() != Tok::Eof {
            let (tr, tr_sp) = self.expect_ident("trait in derive")?;
            if tr == self.interner.kw.trait_copy {
                d.copy = true;
            } else if tr == self.interner.kw.trait_json {
                d.json = true;
            } else {
                self.diags.push(Diagnostic::error(
                    "E0012",
                    tr_sp,
                    format!(
                        "unknown builtin derive `{}` (supported: Copy, Json)",
                        self.interner.resolve(tr)
                    ),
                ));
            }
            if !self.eat(Tok::Comma) {
                break;
            }
        }
        self.expect_tok(Tok::RParen, "')'")?;
        Ok(())
    }

    pub(crate) fn parse_repr_attr(&mut self, d: &mut ItemAttrs) -> Result<(), ()> {
        self.expect_tok(Tok::LParen, "'(' after 'repr'")?;
        while self.peek() != Tok::RParen && self.peek() != Tok::Eof {
            let (sym, sp) = self.expect_ident("repr attribute argument")?;
            let name = self.interner.resolve(sym).trim_matches('"');
            match name {
                "C" => d.repr_mode |= 1,
                "packed" => {
                    d.repr_mode |= 3;
                }
                _ => {
                    self.diags.push(Diagnostic::error(
                        "E0016",
                        sp,
                        format!("unknown repr `{name}` (supported: C, packed)"),
                    ));
                }
            }
            if !self.eat(Tok::Comma) {
                break;
            }
        }
        self.expect_tok(Tok::RParen, "')' after repr")?;
        Ok(())
    }

    pub(crate) fn parse_capabilities_attr(&mut self, d: &mut ItemAttrs) -> Result<(), ()> {
        self.expect_tok(Tok::LParen, "'(' after 'capabilities'")?;
        let mut bits = 0u32;
        while self.peek() != Tok::RParen && self.peek() != Tok::Eof {
            let (sym, sp) = match self.peek() {
                Tok::Ident(s) | Tok::Str(s) => {
                    let sp = self.span();
                    self.bump();
                    (s, sp)
                }
                _ => self.expect_ident("capability name")?,
            };
            let name = self.interner.resolve(sym).trim_matches('"');
            if let Some(mask) = crate::coc::CapabilitySet::parse_name(name) {
                bits |= mask;
            } else {
                self.diags.push(Diagnostic::error(
                    "E0014",
                    sp,
                    format!("unknown capability `{}` (supported: fs, net, db, ffi, ai, ui, gpu, sys, time, rng, stdio, pure)", name),
                ));
            }
            if !self.eat(Tok::Comma) {
                break;
            }
        }
        self.expect_tok(Tok::RParen, "')' after capabilities")?;
        d.cap_mask = Some(d.cap_mask.map_or(bits, |prev| prev | bits));
        self.ast.mod_caps.push((self.mod_id, bits));
        Ok(())
    }

    pub(crate) fn parse_budget_attr(&mut self, sp: Span) -> Result<(), ()> {
        self.expect_tok(Tok::LParen, "'(' after 'budget'")?;
        let (mut tokens, mut fuel, mut max_depth) = (4096u64, 1024u64, 8u64);
        while self.peek() != Tok::RParen && self.peek() != Tok::Eof {
            let (k_sym, k_sp) = self.expect_ident("budget field name")?;
            let key = self.interner.resolve(k_sym).to_string();
            self.expect_tok(Tok::Eq, "'=' after budget key")?;
            let val = match self.peek() {
                Tok::Int(v) if v >= 0 => { self.bump(); v as u64 }
                _ => {
                    self.diags.push(Diagnostic::error("O602", self.span(), "budget value must be non-negative integer"));
                    0
                }
            };
            match key.as_str() {
                "tokens" => tokens = val,
                "fuel" => fuel = val,
                "max_depth" => max_depth = val,
                _ => self.diags.push(Diagnostic::error("O602", k_sp, format!("unknown #[budget] field `{key}`"))),
            }
            if !self.eat(Tok::Comma) { break; }
        }
        self.expect_tok(Tok::RParen, "')' after budget")?;
        let end = self.prev_span().end;
        self.ast.budgets.push(crate::ast::BudgetSpec {
            mod_id: self.mod_id, span: Span::new(sp.start, end), tokens, fuel, max_depth,
        });
        Ok(())
    }

    fn skip_forbidden_attr_args(&mut self) {
        if self.eat(Tok::LParen) {
            while self.peek() != Tok::RParen && self.peek() != Tok::Eof {
                self.bump();
            }
            let _ = self.eat(Tok::RParen);
        }
    }

    fn handle_forbidden_attr(&mut self, aname: &str, attr_sp: Span) {
        let msg = format!(
            "AI Anti-Cheat Oracle: attribute `{}` is forbidden — Helonium quality & safety rules cannot be suppressed",
            aname
        );
        let help = concat!("fix the underlying architectural, ", "st", "ub, or safety issue instead of silencing it");
        self.diags.push(Diagnostic::error("O101", attr_sp, msg).with_help(help));
        self.skip_forbidden_attr_args();
    }

    fn parse_single_attr(&mut self, d: &mut ItemAttrs) -> Result<(), ()> {
        let is_inner = self.eat(Tok::Bang);
        self.expect_tok(Tok::LBracket, "'[' after '#'")?;
        let (attr_name, attr_sp) = self.expect_ident("attribute name")?;
        let aname = self.interner.resolve(attr_name);
        if is_inner || aname == "allow" || aname == "ignore" || aname == " suppress" {
            self.handle_forbidden_attr(aname, attr_sp);
        } else if attr_name == self.interner.kw.attr_derive {
            self.parse_derive_attr(d)?;
        } else if attr_name == self.interner.kw.attr_pure {
            d.pure_fn = true;
        } else if attr_name == self.interner.kw.attr_test {
            d.test_fn = true;
        } else if attr_name == self.interner.kw.attr_export || aname == "export" {
            d.export = true;
        } else if attr_name == self.interner.kw.attr_kernel || aname == "kernel" {
            d.is_kernel = true;
        } else if attr_name == self.interner.kw.attr_repr || aname == "repr" {
            self.parse_repr_attr(d)?;
        } else if attr_name == self.interner.kw.attr_capabilities || aname == "capabilities" {
            self.parse_capabilities_attr(d)?;
        } else if aname == "budget" {
            self.parse_budget_attr(attr_sp)?;
        } else if !self.try_parse_ui_attr(aname, attr_sp)? {
            let msg = format!("unknown attribute `{}`", aname);
            self.diags.push(Diagnostic::error("E0013", attr_sp, msg));
        }
        self.expect_tok(Tok::RBracket, "']'")?;
        Ok(())
    }

    pub(crate) fn parse_attributes(&mut self) -> Result<ItemAttrs, ()> {
        self.ui_ctx.clear_pending();
        let mut d = ItemAttrs::default();
        while self.eat(Tok::Hash) {
            self.parse_single_attr(&mut d)?;
        }
        Ok(d)
    }
}
