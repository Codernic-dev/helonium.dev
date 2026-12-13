// SPDX-License-Identifier: Apache-2.0

use super::diagnostic::{Diagnostic, Label};
use super::source_file::{diag_colors, render_marker, FileRole, SourceFile};

#[derive(Clone)]
pub struct MappedFile {
    pub mod_id: u32,
    pub mod_path: String,
    pub role: FileRole,
    pub base_offset: u32,
    pub end_offset: u32,
    pub line_count: usize,
    pub sf: SourceFile,
    pub cap_mask: u32,
}

#[derive(Clone, Default)]
pub struct SourceMap {
    pub files: Vec<MappedFile>,
    next_offset: u32,
}

impl SourceMap {
    pub fn new() -> Self {
        Self {
            files: Vec::new(),
            next_offset: 0,
        }
    }

    pub fn add_file(
        &mut self,
        mod_path: impl Into<String>,
        display_name: impl Into<String>,
        src: impl Into<String>,
        role: FileRole,
    ) -> (u32, u32) {
        let src_str = src.into();
        let line_count = src_str.bytes().filter(|&b| b == b'\n').count() + 1;
        let base = self.next_offset;
        let byte_len = src_str.len() as u32;
        let end = base + byte_len;
        self.next_offset = end + 16; // safety gap between files

        let mod_id = self.files.len() as u32;
        self.files.push(MappedFile {
            mod_id,
            mod_path: mod_path.into(),
            role,
            base_offset: base,
            end_offset: end,
            line_count,
            sf: SourceFile::new(display_name, src_str),
            cap_mask: 0x1F,
        });
        (mod_id, base)
    }

    pub fn set_file_caps(&mut self, mod_id: u32, cap_mask: u32) {
        if let Some(mf) = self.files.get_mut(mod_id as usize) {
            mf.cap_mask = cap_mask;
        }
    }

    pub fn file_for_pos(&self, pos: u32) -> Option<&MappedFile> {
        if self.files.is_empty() {
            return None;
        }
        let idx = match self.files.binary_search_by_key(&pos, |f| f.base_offset) {
            Ok(i) => i,
            Err(i) => i.saturating_sub(1),
        };
        self.files.get(idx)
    }

    pub fn total_lines(&self) -> usize {
        self.files.iter().map(|f| f.line_count).sum()
    }

    fn render_map_label(
        &self,
        lbl: &Label,
        idx: usize,
        colors: (&'static str, &'static str, &'static str, &'static str, &'static str),
    ) -> Option<String> {
        let mf = self.file_for_pos(lbl.span.start)?;
        let local_start = lbl.span.start.saturating_sub(mf.base_offset);
        let (line, col, line_str) = mf.sf.line_col(local_start);
        let arrow = if idx == 0 { "-->" } else { ":::" };
        let gutter_width = line.to_string().len().max(2);
        let pad = " ".repeat(gutter_width);
        let mut s = format!(
            "  {arrow_col}{arrow}{rst} {}:{}:{}\n",
            mf.sf.name, line, col, arrow_col = colors.1, rst = colors.4
        );
        s.push_str(&format!(" {pad} {}|{}\n", colors.1, colors.4));
        s.push_str(&format!(
            " {:>width$} {}|{} {}\n",
            line, colors.1, colors.4, line_str, width = gutter_width
        ));
        s.push_str(&render_marker(lbl, col, line_str.len(), &pad, colors));
        Some(s)
    }

    pub fn render_diagnostic(&self, diag: &Diagnostic, color: bool) -> String {
        let colors = diag_colors(color);
        let is_oracle = diag.code.starts_with('O');
        let tag = if is_oracle { "oracle-error" } else { "error" };
        let mut out = format!(
            "{tag_col}{tag}[{}]{rst}{bold}: {}{rst}\n",
            diag.code, diag.message, tag_col = colors.0, rst = colors.4, bold = colors.3
        );
        for (idx, lbl) in diag.labels.iter().enumerate() {
            if let Some(lbl_str) = self.render_map_label(lbl, idx, colors) {
                out.push_str(&lbl_str);
            }
        }
        if let Some(help) = &diag.help {
            out.push_str(&format!("  {}= help{}: {}\n", colors.2, colors.4, help));
        }
        out
    }

    pub fn render_diagnostics(&self, diags: &[Diagnostic], color: bool) -> String {
        let mut out = String::new();
        for d in diags {
            out.push_str(&self.render_diagnostic(d, color));
            out.push('\n');
        }
        out
    }
}
