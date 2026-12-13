// SPDX-License-Identifier: Apache-2.0

use crate::ast::Stmt;

use super::workspace::WorkspaceSnapshot;

#[derive(Clone, Debug)]
pub struct CodeActionItem {
    pub title: String,
    pub uri: String,
    pub start_line: u32,
    pub start_char: u32,
    pub end_line: u32,
    pub end_char: u32,
    pub new_text: String,
}

pub fn code_actions_semantic(snap: &WorkspaceSnapshot, uri: &str, line: u32, col: u32) -> Vec<CodeActionItem> {
    let mut out = Vec::new();
    let Some(off) = snap.offset_for_uri_pos(uri, line, col) else { return out };
    for d in &snap.diagnostics {
        if let Some(fix) = &d.suggested_fix {
            if let Some((fu, sl, sc, el, ec)) = snap.location_for_span(fix.span) {
                if fu == uri && fix.span.start <= off + 16 && off <= fix.span.end + 16 {
                    out.push(CodeActionItem {
                        title: fix.message.clone(), uri: fu,
                        start_line: sl, start_char: sc, end_line: el, end_char: ec,
                        new_text: fix.replacement.clone(),
                    });
                }
            }
        }
    }
    for h in &snap.holes {
        if let Some((hu, sl, sc, el, ec)) = snap.location_for_span(h.span) {
            if hu == uri && h.span.start <= off + 8 && off <= h.span.end + 8 {
                for (name, ty) in &h.in_scope {
                    if *ty == h.expected_type {
                        out.push(CodeActionItem {
                            title: format!("Fill hole `??` with `{name}: {ty}`"), uri: hu.clone(),
                            start_line: sl, start_char: sc, end_line: el, end_char: ec,
                            new_text: name.clone(),
                        });
                    }
                }
            }
        }
    }
    out
}

pub fn inlay_hints_semantic(snap: &WorkspaceSnapshot, uri: &str) -> Vec<(u32, u32, String)> {
    let mut hints = Vec::new();
    let Some(env) = snap.env.as_ref() else { return hints };
    for (fidx, f) in snap.ast.funcs.iter().enumerate() {
        let Some(Some(cf)) = snap.fn_opts.get(fidx) else { continue };
        for &sid in &f.body.stmts {
            if let Stmt::Let { name, name_span, ty: None, .. } = snap.ast.stmt(sid) {
                if let Some((lu, _, _, el, ec)) = snap.location_for_span(*name_span) {
                    if lu == uri {
                        if let Some(loc) = cf.locals.iter().find(|l| l.name == *name && l.span == *name_span) {
                            hints.push((el, ec, format!(": {}", env.format_ty(loc.ty, &snap.interner))));
                        }
                    }
                }
            }
        }
    }
    hints
}
