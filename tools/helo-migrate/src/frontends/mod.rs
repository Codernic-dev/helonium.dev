// Copyright (c) Tadeop. All rights reserved.
// Polyglot frontends for `helo-migrate`: Rust, Python, TypeScript, and Go.

pub mod detect;
pub mod go;
pub mod python;
pub mod typescript;

use std::path::Path;
use crate::audit::parse_and_audit;
use crate::lower::lower_crate_to_mig;
use crate::model::{AuditReport, MigProject, SourceLang};
pub use detect::{detect_source_lang, parse_source_lang};

pub fn parse_and_audit_polyglot(
    path: &Path,
    explicit_lang: SourceLang,
) -> Result<(MigProject, AuditReport), String> {
    let lang = detect_source_lang(path, explicit_lang);
    match lang {
        SourceLang::Python => python::parse_and_audit_python(path),
        SourceLang::TypeScript => typescript::parse_and_audit_typescript(path),
        SourceLang::Go => go::parse_and_audit_go(path),
        SourceLang::Rust | SourceLang::Auto => {
            let (parsed, report) = parse_and_audit(path)?;
            let proj = lower_crate_to_mig(&parsed);
            Ok((proj, report))
        }
    }
}
