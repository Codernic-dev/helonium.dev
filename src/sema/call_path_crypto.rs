// SPDX-License-Identifier: Apache-2.0

use crate::ast::ExprId;
use crate::intern::Sym;
use crate::rt::RtOp;
use crate::span::{Diagnostic, Span};

use super::checker_core::FnChecker;
use super::scope_types::{CallKind, ReceiverBorrow};
use super::types::TypeId;

impl<'a> FnChecker<'a> {
    pub(super) fn check_crypto_path_calls(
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
            "crypto" => self.check_crypto_call(eid, sp, mspan, mname, args),
            "auth" => self.check_auth_call(eid, sp, mspan, mname, args),
            _ => None,
        }
    }

    fn check_bytes_args(&mut self, sp: Span, mname: &str, args: &[ExprId], count: usize) -> bool {
        if args.len() != count {
            self.diags.push(Diagnostic::error("E0061", sp, format!("`crypto::{mname}` takes {count} argument(s), found {}", args.len())));
            return false;
        }
        let ref_bytes = self.env.get_ref(TypeId::BYTES, false).unwrap_or(TypeId::BYTES);
        for &ae in args {
            let got = self.check_expr(ae, Some(ref_bytes));
            if got != ref_bytes && got != TypeId::BYTES && got != TypeId::ERROR {
                self.type_mismatch(self.ast.expr_span(ae), ref_bytes, got);
            }
        }
        true
    }

    fn check_pass_hash_args(&mut self, sp: Span, args: &[ExprId]) {
        let ref_bytes = self.env.get_ref(TypeId::BYTES, false).unwrap_or(TypeId::BYTES);
        if args.len() != 2 {
            self.diags.push(Diagnostic::error("E0061", sp, format!("`crypto::password_hash` takes 2 arguments, found {}", args.len())));
        }
        if let Some(&a0) = args.first() {
            let got = self.check_expr(a0, Some(TypeId::STR));
            if got != TypeId::STR && got != TypeId::ERROR { self.type_mismatch(self.ast.expr_span(a0), TypeId::STR, got); }
        }
        if let Some(&a1) = args.get(1) {
            let got = self.check_expr(a1, Some(ref_bytes));
            if got != ref_bytes && got != TypeId::BYTES && got != TypeId::ERROR { self.type_mismatch(self.ast.expr_span(a1), ref_bytes, got); }
        }
    }

    fn check_crypto_call(&mut self, eid: ExprId, sp: Span, ms: Span, mname: &str, args: &[ExprId]) -> Option<TypeId> {
        let (op, ret_ty) = match mname {
            "sha256" if self.check_bytes_args(sp, mname, args, 1) => (RtOp::CryptoSha256, TypeId::BYTES),
            "blake3" if self.check_bytes_args(sp, mname, args, 1) => (RtOp::CryptoBlake3, TypeId::BYTES),
            "hmac_sha256" if self.check_bytes_args(sp, mname, args, 2) => (RtOp::CryptoHmacSha256, TypeId::BYTES),
            "constant_time_eq" if self.check_bytes_args(sp, mname, args, 2) => (RtOp::CryptoConstTimeEq, TypeId::BOOL),
            "chacha20_poly1305_seal" if self.check_bytes_args(sp, mname, args, 3) => (RtOp::CryptoChaChaSeal, TypeId::BYTES),
            "chacha20_poly1305_open" if self.check_bytes_args(sp, mname, args, 3) => (RtOp::CryptoChaChaOpen, TypeId::BYTES),
            "ed25519_derive_pub" if self.check_bytes_args(sp, mname, args, 1) => (RtOp::CryptoDerivePub, TypeId::BYTES),
            "ed25519_sign" if self.check_bytes_args(sp, mname, args, 2) => (RtOp::CryptoSign, TypeId::BYTES),
            "ed25519_verify" if self.check_bytes_args(sp, mname, args, 3) => (RtOp::CryptoVerify, TypeId::BOOL),
            "random_bytes" => {
                self.check_args_exact(sp, "crypto::random_bytes", args, &[TypeId::I64]);
                (RtOp::CryptoRandomBytes, TypeId::BYTES)
            }
            "password_hash" => {
                self.check_pass_hash_args(sp, args);
                (RtOp::CryptoPasswordHash, TypeId::STR)
            }
            "password_verify" => {
                self.check_args_exact(sp, "crypto::password_verify", args, &[TypeId::STR, TypeId::STR]);
                (RtOp::CryptoPasswordVerify, TypeId::BOOL)
            }
            _ => {
                if let Some(ext) = self.check_crypto_ext_call(sp, mname, args) {
                    ext
                } else {
                    self.diags.push(Diagnostic::error("E0425", ms, format!("unknown `crypto::` function `{mname}`")));
                    return Some(TypeId::ERROR);
                }
            }
        };
        self.out.meta_mut(eid).call = Some(CallKind::Rt { op, extra_const0: None, recv_mode: ReceiverBorrow::None });
        Some(ret_ty)
    }

    fn check_crypto_ext_call(&mut self, sp: Span, mname: &str, args: &[ExprId]) -> Option<(RtOp, TypeId)> {
        let bytes_ref = self.env.get_ref(TypeId::BYTES, false).unwrap_or(TypeId::BYTES);
        let bytes_mut = self.env.get_ref(TypeId::BYTES, true).unwrap_or(TypeId::BYTES);
        let opt_bytes = self.env.get_option(TypeId::BYTES).unwrap_or(TypeId::ERROR);
        Some(match mname {
            "aes_256_gcm_seal" if self.check_bytes_args(sp, mname, args, 4) => (RtOp::CryptoAes256GcmSeal, TypeId::BYTES),
            "aes_256_gcm_open" if self.check_bytes_args(sp, mname, args, 4) => (RtOp::CryptoAes256GcmOpen, opt_bytes),
            "stripe_verify_sig" => {
                self.check_args_exact(sp, "crypto::stripe_verify_sig", args, &[bytes_ref, TypeId::STR, TypeId::SECRET_STR, TypeId::I64, TypeId::I64]);
                (RtOp::CryptoStripeVerifySig, TypeId::BOOL)
            }
            "zeroize_bytes" => {
                self.check_args_exact(sp, "crypto::zeroize_bytes", args, &[bytes_mut]);
                (RtOp::CryptoZeroizeBytes, TypeId::UNIT)
            }
            _ => return None,
        })
    }

    fn check_auth_call(&mut self, eid: ExprId, sp: Span, ms: Span, mname: &str, args: &[ExprId]) -> Option<TypeId> {
        let (op, exp, ret) = match mname {
            "jwt_sign_hs256" => (RtOp::AuthJwtSign, vec![TypeId::STR, TypeId::SECRET_STR, TypeId::I64], TypeId::STR),
            "jwt_verify_hs256" => (RtOp::AuthJwtVerify, vec![TypeId::STR, TypeId::SECRET_STR, TypeId::I64], TypeId::STR),
            _ => {
                self.diags.push(Diagnostic::error("E0425", ms, format!("unknown `auth::` function `{mname}`")));
                return Some(TypeId::ERROR);
            }
        };
        self.check_args_exact(sp, mname, args, &exp);
        self.out.meta_mut(eid).call = Some(CallKind::Rt { op, extra_const0: None, recv_mode: ReceiverBorrow::None });
        Some(ret)
    }
}
