// SPDX-License-Identifier: Apache-2.0

use crate::ast::ExprId;
use crate::intern::Sym;
use crate::rt::RtOp;
use crate::span::{Diagnostic, Span};

use super::checker_core::FnChecker;
use super::scope_types::{CallKind, ReceiverBorrow};
use super::types::TypeId;

impl<'a> FnChecker<'a> {
    pub(super) fn check_std_data_path_calls(
        &mut self,
        eid: ExprId,
        sp: Span,
        ns: Sym,
        mspan: Span,
        mname: &str,
        args: &[ExprId],
    ) -> Option<TypeId> {
        let mod_name = self.interner.resolve(ns);
        match mod_name {
            "toml" => self.check_toml_call(eid, sp, mspan, mname, args),
            "csv" => self.check_csv_call(eid, sp, mspan, mname, args),
            "encoding" => self.check_encoding_call(eid, sp, mspan, mname, args),
            "regex" => self.check_regex_call(eid, sp, mspan, mname, args),
            "zip" => self.check_zip_call(eid, mspan, mname, args),
            "doc" => self.check_doc_call(eid, sp, mspan, mname, args),
            _ => None,
        }
    }

    fn check_toml_call(&mut self, eid: ExprId, sp: Span, ms: Span, mname: &str, args: &[ExprId]) -> Option<TypeId> {
        let (op, exp, ret) = match mname {
            "parse" => (RtOp::TomlParse, vec![TypeId::STR], TypeId::JSON),
            "stringify" => (RtOp::TomlStringify, vec![TypeId::JSON], TypeId::STR),
            _ => {
                self.diags.push(Diagnostic::error("E0425", ms, format!("unknown `toml::` function `{mname}`")));
                return Some(TypeId::ERROR);
            }
        };
        self.check_args_exact(sp, mname, args, &exp);
        self.out.meta_mut(eid).call = Some(CallKind::Rt { op, extra_const0: None, recv_mode: ReceiverBorrow::None });
        Some(ret)
    }

    fn check_csv_call(&mut self, eid: ExprId, sp: Span, ms: Span, mname: &str, args: &[ExprId]) -> Option<TypeId> {
        let (op, exp, ret) = match mname {
            "parse" => (RtOp::CsvParse, vec![TypeId::STR], TypeId::JSON),
            "row_count" => (RtOp::CsvRowCount, vec![TypeId::STR], TypeId::I64),
            "cell" => (RtOp::CsvCellGet, vec![TypeId::STR, TypeId::I64, TypeId::I64], TypeId::STR),
            "stringify" => (RtOp::CsvStringify, vec![TypeId::JSON], TypeId::STR),
            _ => {
                self.diags.push(Diagnostic::error("E0425", ms, format!("unknown `csv::` function `{mname}`")));
                return Some(TypeId::ERROR);
            }
        };
        self.check_args_exact(sp, mname, args, &exp);
        self.out.meta_mut(eid).call = Some(CallKind::Rt { op, extra_const0: None, recv_mode: ReceiverBorrow::None });
        Some(ret)
    }

    fn check_encoding_call(&mut self, eid: ExprId, sp: Span, ms: Span, mname: &str, args: &[ExprId]) -> Option<TypeId> {
        let ref_bytes = self.env.get_ref(TypeId::BYTES, false).unwrap_or(TypeId::BYTES);
        if mname == "base64_encode" || mname == "hex_encode" {
            let op = if mname == "base64_encode" { RtOp::Base64Encode } else { RtOp::HexEncode };
            if args.len() != 1 {
                self.diags.push(Diagnostic::error("E0061", ms, format!("`encoding::{mname}` takes 1 argument, found {}", args.len())));
            }
            if let Some(&ae) = args.first() {
                let got = self.check_expr(ae, Some(ref_bytes));
                if got != ref_bytes && got != TypeId::BYTES && got != TypeId::ERROR {
                    self.type_mismatch(self.ast.expr_span(ae), ref_bytes, got);
                }
            }
            self.out.meta_mut(eid).call = Some(CallKind::Rt { op, extra_const0: None, recv_mode: ReceiverBorrow::None });
            return Some(TypeId::STR);
        }
        let (op, exp, ret) = match mname {
            "base64_decode" => (RtOp::Base64Decode, vec![TypeId::STR], TypeId::BYTES),
            "hex_decode" => (RtOp::HexDecode, vec![TypeId::STR], TypeId::BYTES),
            "url_encode" => (RtOp::UrlEncode, vec![TypeId::STR], TypeId::STR),
            "url_decode" => (RtOp::UrlDecode, vec![TypeId::STR], TypeId::STR),
            _ => {
                self.diags.push(Diagnostic::error("E0425", ms, format!("unknown `encoding::` function `{mname}`")));
                return Some(TypeId::ERROR);
            }
        };
        self.check_args_exact(sp, mname, args, &exp);
        self.out.meta_mut(eid).call = Some(CallKind::Rt { op, extra_const0: None, recv_mode: ReceiverBorrow::None });
        Some(ret)
    }

    fn check_regex_call(&mut self, eid: ExprId, sp: Span, ms: Span, mname: &str, args: &[ExprId]) -> Option<TypeId> {
        let (op, exp, ret) = match mname {
            "is_match" => (RtOp::RegexIsMatch, vec![TypeId::STR, TypeId::STR], TypeId::BOOL),
            "find" => (RtOp::RegexFind, vec![TypeId::STR, TypeId::STR], TypeId::STR),
            "find_all" => (RtOp::RegexFindAll, vec![TypeId::STR, TypeId::STR], TypeId::VEC_STR),
            "replace_all" => (RtOp::RegexReplaceAll, vec![TypeId::STR, TypeId::STR, TypeId::STR], TypeId::STR),
            _ => {
                self.diags.push(Diagnostic::error("E0425", ms, format!("unknown `regex::` function `{mname}`")));
                return Some(TypeId::ERROR);
            }
        };
        self.check_args_exact(sp, mname, args, &exp);
        self.out.meta_mut(eid).call = Some(CallKind::Rt { op, extra_const0: None, recv_mode: ReceiverBorrow::None });
        Some(ret)
    }

    fn check_ref_or_val(&mut self, arg_e: ExprId, base_ty: TypeId) {
        let ref_ty = self.env.get_ref(base_ty, false).unwrap_or(base_ty);
        let got = self.check_expr(arg_e, Some(ref_ty));
        if got != ref_ty && got != base_ty && got != TypeId::ERROR {
            self.type_mismatch(self.ast.expr_span(arg_e), ref_ty, got);
        }
    }

    fn check_zip_call(&mut self, eid: ExprId, ms: Span, mname: &str, args: &[ExprId]) -> Option<TypeId> {
        let (op, arg_ty, ret) = match mname {
            "pack_entries" => (RtOp::ZipPackJson, TypeId::JSON, TypeId::BYTES),
            "unpack_entries" => (RtOp::ZipUnpackJson, TypeId::BYTES, TypeId::JSON),
            _ => {
                self.diags.push(Diagnostic::error("E0425", ms, format!("unknown `zip::` function `{mname}`")));
                return Some(TypeId::ERROR);
            }
        };
        if args.len() != 1 {
            self.diags.push(Diagnostic::error("E0061", ms, format!("`zip::{mname}` takes 1 argument, found {}", args.len())));
        }
        if let Some(&ae) = args.first() { self.check_ref_or_val(ae, arg_ty); }
        self.out.meta_mut(eid).call = Some(CallKind::Rt { op, extra_const0: None, recv_mode: ReceiverBorrow::None });
        Some(ret)
    }

    fn check_doc_call(&mut self, eid: ExprId, sp: Span, ms: Span, mname: &str, args: &[ExprId]) -> Option<TypeId> {
        match mname {
            "docx_render" => {
                if args.len() != 2 {
                    self.diags.push(Diagnostic::error("E0061", ms, format!("`doc::docx_render` takes 2 arguments, found {}", args.len())));
                }
                if let Some(&a0) = args.first() { self.check_ref_or_val(a0, TypeId::BYTES); }
                if let Some(&a1) = args.get(1) { self.check_ref_or_val(a1, TypeId::JSON); }
                self.out.meta_mut(eid).call = Some(CallKind::Rt { op: RtOp::DocDocxRender, extra_const0: None, recv_mode: ReceiverBorrow::None });
                Some(TypeId::BYTES)
            }
            "pdf_render_text" => {
                self.check_args_exact(sp, "doc::pdf_render_text", args, &[TypeId::STR, TypeId::STR]);
                self.out.meta_mut(eid).call = Some(CallKind::Rt { op: RtOp::DocPdfRenderText, extra_const0: None, recv_mode: ReceiverBorrow::None });
                Some(TypeId::BYTES)
            }
            _ => {
                self.diags.push(Diagnostic::error("E0425", ms, format!("unknown `doc::` function `{mname}`")));
                Some(TypeId::ERROR)
            }
        }
    }
}
