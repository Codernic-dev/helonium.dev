// SPDX-License-Identifier: Apache-2.0

use std::borrow::Cow;
use std::collections::HashMap;

use crate::ast::{Ast, BinOp, Expr, ExprId, ModId, UiAstMeta};
use crate::intern::Interner;
use crate::lexer::lex_with_offset;
use crate::loader::project::maybe_synth_test_runner;
use crate::loader::ui_roles::UiProjectBundle;
use crate::loader::LoadedProject;
use crate::parser::Parser;
use crate::span::{Diagnostic, FileRole, MappedFile, SourceMap, Span};

#[derive(Clone, Debug)]
pub struct MutantSite {
    pub file_idx: usize,
    pub start: usize,
    pub end: usize,
    pub replacement: String,
    pub desc: String,
}

fn binop_mutation(op: BinOp) -> Option<(&'static str, &'static str)> {
    Some(match op {
        BinOp::Add => ("+", "-"),
        BinOp::Sub => ("-", "+"),
        BinOp::Lt => ("<", "<="),
        BinOp::Le => ("<=", "<"),
        BinOp::Gt => (">", ">="),
        BinOp::Ge => (">=", ">"),
        BinOp::Eq => ("==", "!="),
        BinOp::Ne => ("!=", "=="),
        BinOp::And => ("&&", "||"),
        BinOp::Or => ("||", "&&"),
        _ => return None,
    })
}

fn is_mutable_src_file(mf: &MappedFile) -> bool {
    let prod_role = matches!(
        mf.role,
        FileRole::Prod | FileRole::Domain | FileRole::Port | FileRole::Adapter | FileRole::Main
    ) || mf.role.is_ui();
    prod_role && (mf.sf.name.starts_with("src/") || mf.sf.name.contains("/src/"))
}

fn push_expr_mutant(file_idx: usize, mf: &MappedFile, ast: &Ast, eid: ExprId, sp: Span, out: &mut Vec<MutantSite>) {
    let (src, fname, base) = (mf.sf.src.as_str(), mf.sf.name.as_str(), mf.base_offset);
    match &ast.exprs[eid.0 as usize] {
        Expr::Binary { op, lhs, rhs } => {
            let Some((orig, rep)) = binop_mutation(*op) else { return; };
            let (lhs_end, rhs_start) = (ast.expr_span(*lhs).end, ast.expr_span(*rhs).start);
            if lhs_end < base || rhs_start > mf.end_offset || lhs_end >= rhs_start { return; }
            let (lo, hi) = ((lhs_end - base) as usize, (rhs_start - base) as usize);
            if hi <= src.len() && src.is_char_boundary(lo) && src.is_char_boundary(hi) {
                if let Some(rel) = src[lo..hi].find(orig) {
                    let pos = lo + rel;
                    out.push(MutantSite {
                        file_idx, start: pos, end: pos + orig.len(),
                        replacement: rep.to_string(), desc: format!("{fname}@byte{pos}: `{orig}` -> `{rep}`"),
                    });
                }
            }
        }
        Expr::Bool(b) => {
            let (start, end) = ((sp.start - base) as usize, (sp.end - base) as usize);
            let expect = if *b { "true" } else { "false" };
            let rep = if *b { "false" } else { "true" };
            if src.get(start..end) == Some(expect) {
                out.push(MutantSite {
                    file_idx, start, end, replacement: rep.to_string(),
                    desc: format!("{fname}@byte{start}: `{b}` -> `{rep}`"),
                });
            }
        }
        _ => {}
    }
}

pub fn collect_mutants_from_project(proj: &LoadedProject, only_src: bool) -> Vec<MutantSite> {
    let mut sites = Vec::new();
    for (file_idx, mf) in proj.source_map.files.iter().enumerate() {
        if mf.role == FileRole::Synthetic || (only_src && !is_mutable_src_file(mf)) { continue; }
        let prod_ranges: Vec<Span> = proj.ast.funcs.iter()
            .filter(|f| f.mod_id.0 == mf.mod_id && !f.is_test && f.body.span.end > f.body.span.start)
            .map(|f| f.body.span).collect();
        if prod_ranges.is_empty() { continue; }
        for idx in 0..proj.ast.exprs.len() {
            let eid = ExprId(idx as u32);
            let sp = proj.ast.expr_span(eid);
            if sp.start >= mf.base_offset && sp.end <= mf.end_offset
                && prod_ranges.iter().any(|r| sp.start >= r.start && sp.end <= r.end)
            {
                push_expr_mutant(file_idx, mf, &proj.ast, eid, sp, &mut sites);
            }
        }
    }
    sites
}

fn apply_site_patch(src: &str, site: &MutantSite) -> String {
    let mut out = String::with_capacity(src.len() + site.replacement.len());
    out.push_str(&src[..site.start]);
    out.push_str(&site.replacement);
    out.push_str(&src[site.end..]);
    out
}

pub fn rebuild_mutated_project(
    base: &LoadedProject,
    site: &MutantSite,
) -> Result<LoadedProject, (SourceMap, Vec<Diagnostic>)> {
    let total_bytes: usize = base.source_map.files.iter()
        .filter(|f| f.role != FileRole::Synthetic).map(|f| f.sf.src.len()).sum();
    let (mut smap, mut interner, mut ast) = (
        SourceMap::new(),
        Interner::with_capacity(total_bytes / 16 + 128),
        Ast::with_capacity(total_bytes / 6 + 64),
    );
    let (mut ui_meta, mut old_to_new) = (UiAstMeta::default(), HashMap::new());
    for (idx, mf) in base.source_map.files.iter().enumerate() {
        if mf.role == FileRole::Synthetic { continue; }
        let src: Cow<'_, str> = if idx == site.file_idx {
            Cow::Owned(apply_site_patch(&mf.sf.src, site))
        } else {
            Cow::Borrowed(mf.sf.src.as_str())
        };
        let (raw_id, base_off) = smap.add_file(mf.mod_path.clone(), mf.sf.name.clone(), src.as_ref(), mf.role);
        smap.set_file_caps(raw_id, mf.cap_mask);
        let mod_id = ModId(raw_id);
        old_to_new.insert(mf.mod_id, mod_id);
        let tokens = lex_with_offset(src.as_ref(), base_off, &mut interner).map_err(|d| (smap.clone(), d))?;
        Parser::parse_module_with_ui(&tokens, &interner, mod_id, &mut ast, &mut ui_meta).map_err(|d| (smap.clone(), d))?;
    }
    let mut mod_by_path = HashMap::with_capacity(base.mod_by_path.len());
    for (k, v) in &base.mod_by_path {
        if let Some(&new_id) = old_to_new.get(&v.0) { mod_by_path.insert(k.clone(), new_id); }
    }
    maybe_synth_test_runner(base.mode, &mut ast, &mut interner, &mut smap, &mut mod_by_path)
        .map_err(|d| (smap.clone(), d))?;
    Ok(LoadedProject {
        project_name: base.project_name.clone(), root_dir: base.root_dir.clone(), src_root: base.src_root.clone(),
        mode: base.mode, oracle_cfg: base.oracle_cfg.clone(), source_map: smap, interner, ast, mod_by_path,
        enabled_features: base.enabled_features.clone(), root_capabilities: base.root_capabilities,
        coc_manifest: base.coc_manifest.clone(), verified_lock_pkgs: base.verified_lock_pkgs,
        ui: UiProjectBundle { registry: base.ui.registry.clone(), meta: ui_meta },
    })
}
