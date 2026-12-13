// SPDX-License-Identifier: Apache-2.0

use super::diagnostic::{Diagnostic, Label};

#[derive(Copy, Clone, Debug, PartialEq, Eq)]
pub enum FileRole {
    Prod,
    Domain,
    Port,
    Adapter,
    Main,
    Mock,
    Test,
    UnitTest,
    IntegTest,
    E2eTest,
    TestUnit,
    TestInteg,
    TestE2e,
    ExternalPkg,
    Synthetic,
    UiShared,
    UiEntity,
    UiFeature,
    UiWidget,
    UiPage,
    UiApp,
}

impl FileRole {
    pub fn label(self) -> &'static str {
        match self {
            FileRole::Prod => "prod",
            FileRole::Domain => "domain",
            FileRole::Port => "port",
            FileRole::Adapter => "adapter",
            FileRole::Main => "main",
            FileRole::Mock => "mock",
            FileRole::Test => "test",
            FileRole::UnitTest | FileRole::TestUnit => "unit",
            FileRole::IntegTest | FileRole::TestInteg => "integ",
            FileRole::E2eTest | FileRole::TestE2e => "e2e",
            FileRole::ExternalPkg => "pkg",
            FileRole::Synthetic => "bench",
            FileRole::UiShared => "ui-shared",
            FileRole::UiEntity => "ui-entity",
            FileRole::UiFeature => "ui-feature",
            FileRole::UiWidget => "ui-widget",
            FileRole::UiPage => "ui-page",
            FileRole::UiApp => "ui-app",
        }
    }

    pub fn is_ui(self) -> bool {
        matches!(
            self,
            FileRole::UiShared
                | FileRole::UiEntity
                | FileRole::UiFeature
                | FileRole::UiWidget
                | FileRole::UiPage
                | FileRole::UiApp
        )
    }

    pub fn ui_layer_rank(self) -> Option<u8> {
        match self {
            FileRole::UiShared => Some(0),
            FileRole::UiEntity => Some(1),
            FileRole::UiFeature => Some(2),
            FileRole::UiWidget => Some(3),
            FileRole::UiPage => Some(4),
            FileRole::UiApp => Some(5),
            _ => None,
        }
    }

    pub fn is_any_test(self) -> bool {
        matches!(
            self,
            FileRole::Test | FileRole::UnitTest | FileRole::IntegTest | FileRole::E2eTest
                | FileRole::TestUnit | FileRole::TestInteg | FileRole::TestE2e
        )
    }
}

#[derive(Clone)]
pub struct SourceFile {
    pub name: String,
    pub src: String,
    line_starts: Vec<u32>,
}

pub(crate) fn diag_colors(
    color: bool,
) -> (&'static str, &'static str, &'static str, &'static str, &'static str) {
    if color {
        ("\x1b[31;1m", "\x1b[34;1m", "\x1b[36;1m", "\x1b[1m", "\x1b[0m")
    } else {
        ("", "", "", "", "")
    }
}

pub(crate) fn render_marker(
    lbl: &Label,
    col: usize,
    line_len: usize,
    pad: &str,
    colors: (&'static str, &'static str, &'static str, &'static str, &'static str),
) -> String {
    let raw_len = lbl.span.end.saturating_sub(lbl.span.start) as usize;
    let max_on_line = line_len.saturating_sub(col.saturating_sub(1)).max(1);
    let underline_len = raw_len.clamp(1, max_on_line);
    let spaces = " ".repeat(col.saturating_sub(1));
    let marker_char = if lbl.is_primary { "^" } else { "-" };
    let marker_color = if lbl.is_primary { colors.0 } else { colors.2 };
    let markers = marker_char.repeat(underline_len);
    if lbl.message.is_empty() {
        format!(" {pad} {}|{} {spaces}{marker_color}{markers}{}\n", colors.1, colors.4, colors.4)
    } else {
        format!(
            " {pad} {}|{} {spaces}{marker_color}{markers} {}{}\n",
            colors.1, colors.4, lbl.message, colors.4
        )
    }
}

impl SourceFile {
    pub fn new(name: impl Into<String>, src: impl Into<String>) -> Self {
        let name = name.into();
        let src = src.into();
        let mut line_starts = Vec::with_capacity(src.len() / 32 + 4);
        line_starts.push(0);
        for (i, b) in src.bytes().enumerate() {
            if b == b'\n' {
                line_starts.push((i + 1) as u32);
            }
        }
        Self { name, src, line_starts }
    }

    /// Returns 1-based (line, col) and the line string slice.
    pub fn line_col(&self, byte_pos: u32) -> (usize, usize, &str) {
        let pos = (byte_pos as usize).min(self.src.len());
        let line_idx = match self.line_starts.binary_search(&(pos as u32)) {
            Ok(i) => i,
            Err(i) => i.saturating_sub(1),
        };
        let line_start = self.line_starts[line_idx] as usize;
        let line_end = self
            .line_starts
            .get(line_idx + 1)
            .map(|&x| (x as usize).saturating_sub(1))
            .unwrap_or(self.src.len());
        let line_str = self.src[line_start..line_end].trim_end_matches('\r');
        let col = pos.saturating_sub(line_start) + 1;
        (line_idx + 1, col, line_str)
    }

    fn render_label(&self, lbl: &Label, idx: usize, colors: (&'static str, &'static str, &'static str, &'static str, &'static str)) -> String {
        let (line, col, line_str) = self.line_col(lbl.span.start);
        let arrow = if idx == 0 { "-->" } else { ":::" };
        let gutter_width = line.to_string().len().max(2);
        let pad = " ".repeat(gutter_width);
        let mut s = format!(
            "  {arrow_col}{arrow}{rst} {}:{}:{}\n",
            self.name, line, col, arrow_col = colors.1, rst = colors.4
        );
        s.push_str(&format!(" {pad} {}|{}\n", colors.1, colors.4));
        s.push_str(&format!(
            " {:>width$} {}|{} {}\n",
            line, colors.1, colors.4, line_str, width = gutter_width
        ));
        s.push_str(&render_marker(lbl, col, line_str.len(), &pad, colors));
        s
    }

    pub fn render_diagnostic(&self, diag: &Diagnostic, color: bool) -> String {
        let colors = diag_colors(color);
        let mut out = format!(
            "{}error[{}]{}{}: {}{}\n",
            colors.0, diag.code, colors.4, colors.3, diag.message, colors.4
        );
        for (idx, lbl) in diag.labels.iter().enumerate() {
            out.push_str(&self.render_label(lbl, idx, colors));
        }
        if let Some(help) = &diag.help {
            out.push_str(&format!("  {}= help{}: {}\n", colors.2, colors.4, help));
        }
        out
    }
}
