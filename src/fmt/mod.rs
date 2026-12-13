// SPDX-License-Identifier: Apache-2.0

pub mod comments;
pub mod fmt_decl;
pub mod fmt_expr;
pub mod fmt_stmt;

use std::fs;
use std::path::{Path, PathBuf};

use crate::ast::{Ast, ModId};
use crate::intern::Interner;
use crate::lexer::scanner::lex;
use crate::parser::Parser;
use crate::span::SourceFile;

fn format_impl_target(
    target: crate::intern::Sym,
    port: Option<crate::intern::Sym>,
    ast: &Ast,
    interner: &Interner,
) -> String {
    let t_name = interner.resolve(target);
    let mut blk = match port {
        Some(p) => format!("impl {} for {}", interner.resolve(p), t_name),
        None => format!("impl {}", t_name),
    };
    blk.push_str(" {\n");
    let methods: Vec<_> = ast.funcs.iter().filter(|f| f.impl_target == Some(target) && f.impl_port == port).collect();
    for (i, m) in methods.iter().enumerate() {
        if i > 0 { blk.push('\n'); }
        let f_str = fmt_decl::fmt_func(m, ast, interner);
        let indented = f_str.lines().map(|l| format!("    {l}")).collect::<Vec<_>>().join("\n");
        blk.push_str(&indented);
        blk.push('\n');
    }
    blk.push('}');
    blk
}

fn format_impl_blocks(ast: &Ast, interner: &Interner, out: &mut Vec<String>) {
    let mut targets: Vec<(crate::intern::Sym, Option<crate::intern::Sym>)> = Vec::new();
    for f in &ast.funcs {
        if let Some(t) = f.impl_target {
            let key = (t, f.impl_port);
            if !targets.contains(&key) {
                targets.push(key);
            }
        }
    }
    for (target, port) in targets {
        out.push(format_impl_target(target, port, ast, interner));
    }
}

pub fn format_ast(ast: &Ast, interner: &Interner) -> String {
    let mut sections: Vec<String> = Vec::new();
    let mods: Vec<String> = ast.mods.iter().map(|m| {
        let p = if m.is_pub { "pub " } else { "" };
        format!("{p}mod {};", interner.resolve(m.name))
    }).collect();
    if !mods.is_empty() { sections.push(mods.join("\n")); }
    let mut uses: Vec<String> = ast.uses.iter().map(|u| fmt_decl::fmt_use(u, interner)).collect();
    uses.sort();
    if !uses.is_empty() { sections.push(uses.join("\n")); }
    for p in &ast.ports { sections.push(fmt_decl::fmt_port(p, ast, interner)); }
    for s in &ast.structs { sections.push(fmt_decl::fmt_struct(s, ast, interner)); }
    for e in &ast.enums { sections.push(fmt_decl::fmt_enum(e, ast, interner)); }
    format_impl_blocks(ast, interner, &mut sections);
    for f in &ast.funcs {
        if f.impl_target.is_none() {
            sections.push(fmt_decl::fmt_func(f, ast, interner));
        }
    }
    let mut out = sections.join("\n\n");
    if !out.ends_with('\n') { out.push('\n'); }
    out
}

pub fn format_source(src: &str) -> Result<String, String> {
    let mut interner = Interner::with_capacity(128);
    let tokens = lex(src, &mut interner).map_err(|diags| {
        let sf = SourceFile::new("<input>", src);
        diags.iter().map(|d| sf.render_diagnostic(d, false)).collect::<Vec<_>>().join("\n")
    })?;
    let mut ast = Ast::with_capacity(tokens.kinds.len());
    Parser::parse_module_into(&tokens, &interner, ModId(0), &mut ast).map_err(|diags| {
        let sf = SourceFile::new("<input>", src);
        diags.iter().map(|d| sf.render_diagnostic(d, false)).collect::<Vec<_>>().join("\n")
    })?;

    let mut sections: Vec<String> = Vec::new();
    let leading = comments::extract_leading_comments(src);
    if !leading.is_empty() { sections.push(leading.join("\n")); }
    if let Some(caps) = comments::extract_capabilities_attr(src) { sections.push(caps); }
    let body = format_ast(&ast, &interner);
    if !body.trim().is_empty() { sections.push(body.trim_end_matches('\n').to_string()); }

    let mut out = sections.join("\n\n");
    if !out.ends_with('\n') { out.push('\n'); }
    Ok(out)
}

fn walk_hl_dir(dir: &Path, files: &mut Vec<PathBuf>) {
    if let Ok(entries) = fs::read_dir(dir) {
        for entry in entries.flatten() {
            let p = entry.path();
            if p.is_dir() {
                walk_hl_dir(&p, files);
            } else if p.extension().is_some_and(|ext| ext == "hl") {
                files.push(p);
            }
        }
    }
}

pub fn format_path(path: &Path, check_only: bool) -> Result<Vec<PathBuf>, String> {
    let mut files = Vec::new();
    if path.is_file() {
        files.push(path.to_path_buf());
    } else {
        walk_hl_dir(path, &mut files);
    }
    files.sort();

    let mut modified = Vec::new();
    for f in files {
        let content = fs::read_to_string(&f).map_err(|e| format!("cannot read {}: {e}", f.display()))?;
        let formatted = format_source(&content)?;
        if formatted != content {
            modified.push(f.clone());
            if !check_only {
                fs::write(&f, &formatted).map_err(|e| format!("cannot write {}: {e}", f.display()))?;
            }
        }
    }
    Ok(modified)
}
