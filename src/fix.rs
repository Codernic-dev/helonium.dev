// SPDX-License-Identifier: Apache-2.0

use std::collections::BTreeMap;
use std::path::Path;
use std::process::ExitCode;

use crate::lib_project::check_project_mode;
use crate::loader::BuildMode;
use crate::rt::json::escape_json_string;
use crate::span::{DiagSeverity, Diagnostic, SourceMap};

#[derive(Clone, Debug)]
pub struct AppliedEdit {
    pub file: String,
    pub start: u32,
    pub end: u32,
    pub code: String,
    pub message: String,
    pub replacement: String,
}

#[derive(Clone, Debug)]
pub struct FixSummary {
    pub ok: bool,
    pub dry_run: bool,
    pub applied: Vec<AppliedEdit>,
    pub remaining_errors: usize,
}

#[derive(Clone)]
struct LocalEdit {
    start: usize,
    end: usize,
    code: String,
    message: String,
    replacement: String,
}

fn collect_diags(path: &Path) -> (Option<SourceMap>, Vec<Diagnostic>) {
    match check_project_mode(path, BuildMode::Prod) {
        Ok((proj, _, _, _)) => (Some(proj.source_map), Vec::new()),
        Err(err) => (Some(err.source_map), err.diags),
    }
}

fn gather_file_edits(sm: &SourceMap, diags: &[Diagnostic]) -> BTreeMap<String, Vec<LocalEdit>> {
    let mut by_file: BTreeMap<String, Vec<LocalEdit>> = BTreeMap::new();
    for d in diags {
        let Some(fix) = d.suggested_fix.as_ref() else { continue };
        let Some(mf) = sm.file_for_pos(fix.span.start) else { continue };
        if fix.span.end > mf.end_offset || fix.span.end < fix.span.start {
            continue;
        }
        let s = (fix.span.start - mf.base_offset) as usize;
        let e = (fix.span.end - mf.base_offset) as usize;
        if e <= mf.sf.src.len() && mf.sf.src.is_char_boundary(s) && mf.sf.src.is_char_boundary(e) {
            by_file.entry(mf.sf.name.clone()).or_default().push(LocalEdit {
                start: s,
                end: e,
                code: d.code.to_string(),
                message: fix.message.clone(),
                replacement: fix.replacement.clone(),
            });
        }
    }
    for list in by_file.values_mut() {
        list.sort_by_key(|ed| (ed.start, ed.end));
        let mut filtered: Vec<LocalEdit> = Vec::with_capacity(list.len());
        let mut last_end = 0usize;
        for ed in list.drain(..) {
            if filtered.is_empty() || ed.start >= last_end {
                last_end = ed.end;
                filtered.push(ed);
            }
        }
        *list = filtered;
    }
    by_file
}

fn resolve_disk_path(base: &Path, rel: &str) -> std::path::PathBuf {
    let direct = Path::new(rel);
    if !rel.is_empty() && direct.is_file() { return direct.to_path_buf(); }
    if base.is_file() { return base.to_path_buf(); }
    let joined = base.join(rel);
    if joined.is_file() { return joined; }
    let in_src = base.join("src").join(rel);
    if in_src.is_file() { return in_src; }
    joined
}

fn apply_file_map(
    base_path: &Path,
    by_file: BTreeMap<String, Vec<LocalEdit>>,
    dry_run: bool,
    applied: &mut Vec<AppliedEdit>,
) -> Result<usize, String> {
    let mut round_count = 0usize;
    for (file, edits) in by_file {
        if edits.is_empty() {
            continue;
        }
        let disk_path = resolve_disk_path(base_path, &file);
        let display = disk_path.to_string_lossy().into_owned();
        let mut text = if dry_run {
            String::new()
        } else {
            std::fs::read_to_string(&disk_path)
                .map_err(|e| format!("failed to read `{display}`: {e}"))?
        };
        for ed in edits.iter().rev() {
            if !dry_run && ed.end <= text.len() {
                text.replace_range(ed.start..ed.end, &ed.replacement);
            }
            applied.push(AppliedEdit {
                file: display.clone(),
                start: ed.start as u32,
                end: ed.end as u32,
                code: ed.code.clone(),
                message: ed.message.clone(),
                replacement: ed.replacement.clone(),
            });
            round_count += 1;
        }
        if !dry_run {
            std::fs::write(&disk_path, text)
                .map_err(|e| format!("failed to write `{display}`: {e}"))?;
        }
    }
    Ok(round_count)
}

fn count_errors(diags: &[Diagnostic]) -> usize {
    diags.iter().filter(|d| d.severity != DiagSeverity::Warning).count()
}

pub fn apply_fixes_to_path(path: &Path, dry_run: bool) -> FixSummary {
    let mut applied = Vec::new();
    let max_rounds = if dry_run { 1 } else { 4 };
    let mut remaining_errors = 0usize;
    for _ in 0..max_rounds {
        let (Some(sm), diags) = collect_diags(path) else { break };
        remaining_errors = count_errors(&diags);
        let edits = gather_file_edits(&sm, &diags);
        let count = apply_file_map(path, edits, dry_run, &mut applied).unwrap_or(0);
        if count == 0 || dry_run {
            break;
        }
    }
    if !dry_run {
        let (_, final_diags) = collect_diags(path);
        remaining_errors = count_errors(&final_diags);
    }
    FixSummary { ok: remaining_errors == 0, dry_run, applied, remaining_errors }
}

pub fn fix_summary_to_json(s: &FixSummary) -> String {
    let items: Vec<String> = s
        .applied
        .iter()
        .map(|a| {
            format!(
                "{{\"file\":\"{}\",\"start\":{},\"end\":{},\"code\":\"{}\",\"message\":\"{}\",\"replacement\":\"{}\"}}",
                escape_json_string(&a.file),
                a.start,
                a.end,
                escape_json_string(&a.code),
                escape_json_string(&a.message),
                escape_json_string(&a.replacement),
            )
        })
        .collect();
    format!(
        "{{\"ok\":{},\"dry_run\":{},\"applied_count\":{},\"remaining_errors\":{},\"applied\":[{}]}}",
        s.ok,
        s.dry_run,
        s.applied.len(),
        s.remaining_errors,
        items.join(",")
    )
}

pub fn cmd_fix(args: &[String]) -> ExitCode {
    let json_mode = args.iter().any(|a| a == "--json");
    let dry_run = args.iter().any(|a| a == "--dry-run");
    let target = args.iter().find(|a| !a.starts_with('-')).map_or(".", String::as_str);
    let summary = apply_fixes_to_path(Path::new(target), dry_run);
    if json_mode {
        println!("{}", fix_summary_to_json(&summary));
    } else {
        let verb = if dry_run { "Would apply" } else { "Applied" };
        println!("{verb} {} fix(es) on `{target}`; remaining errors: {}", summary.applied.len(), summary.remaining_errors);
    }
    if summary.ok { ExitCode::SUCCESS } else { ExitCode::from(1) }
}
