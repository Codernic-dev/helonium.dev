// SPDX-License-Identifier: Apache-2.0

use crate::ui_ir::UiModuleIr;
use super::headless_layout::{layout_ui_module, LayoutNode};
use super::png_font::{encode_png_rgba, glyph_5x7};

struct Canvas {
    w: u32,
    h: u32,
    rgba: Vec<u8>,
}

impl Canvas {
    fn new(w: u32, h: u32, bg: [u8; 4]) -> Self {
        let mut rgba = Vec::with_capacity((w as usize) * (h as usize) * 4);
        for _ in 0..(w as usize * h as usize) {
            rgba.extend_from_slice(&bg);
        }
        Self { w, h, rgba }
    }

    fn put_px(&mut self, x: u32, y: u32, col: [u8; 4]) {
        if x >= self.w || y >= self.h {
            return;
        }
        let idx = ((y as usize) * (self.w as usize) + (x as usize)) * 4;
        self.rgba[idx..idx + 4].copy_from_slice(&col);
    }

    fn fill_rect(&mut self, x: u32, y: u32, w: u32, h: u32, col: [u8; 4]) {
        let x2 = (x + w).min(self.w);
        let y2 = (y + h).min(self.h);
        for py in y..y2 {
            for px in x..x2 {
                self.put_px(px, py, col);
            }
        }
    }

    fn stroke_rect(&mut self, x: u32, y: u32, w: u32, h: u32, col: [u8; 4]) {
        if w == 0 || h == 0 {
            return;
        }
        self.fill_rect(x, y, w, 1, col);
        self.fill_rect(x, y + h - 1, w, 1, col);
        self.fill_rect(x, y, 1, h, col);
        self.fill_rect(x + w - 1, y, 1, h, col);
    }

    fn draw_text(&mut self, mut x: u32, y: u32, text: &str, col: [u8; 4], scale: u32, max_x: u32) {
        for ch in text.chars() {
            if x + 5 * scale >= max_x {
                break;
            }
            let rows = glyph_5x7(ch);
            for (ry, bits) in rows.iter().enumerate() {
                for rx in 0..5u32 {
                    if (bits >> (4 - rx)) & 1 != 0 {
                        self.fill_rect(x + rx * scale, y + (ry as u32) * scale, scale, scale, col);
                    }
                }
            }
            x += 6 * scale;
        }
    }
}

fn draw_node(cv: &mut Canvas, n: &LayoutNode, highlight_id: Option<&str>) {
    let (bg, border, fg) = match n.kind.as_str() {
        "component" => ([15, 23, 42, 255], [30, 41, 59, 255], [148, 163, 184, 255]),
        "card" => ([17, 24, 39, 255], [51, 65, 85, 255], [230, 238, 248, 255]),
        "modal" => ([30, 27, 46, 255], [245, 158, 11, 255], [253, 230, 138, 255]),
        "button" => ([6, 182, 212, 255], [34, 211, 238, 255], [4, 47, 46, 255]),
        "input" => ([2, 6, 23, 255], [71, 85, 105, 255], [226, 232, 240, 255]),
        "image" => ([30, 41, 59, 255], [56, 189, 248, 255], [125, 211, 252, 255]),
        "link" => ([15, 23, 42, 255], [15, 23, 42, 255], [56, 189, 248, 255]),
        _ => ([0, 0, 0, 0], [0, 0, 0, 0], [226, 232, 240, 255]),
    };
    let b = n.bounds;
    if bg[3] > 0 {
        cv.fill_rect(b.x, b.y, b.w, b.h, bg);
    }
    if border[3] > 0 {
        cv.stroke_rect(b.x, b.y, b.w, b.h, border);
    }
    if matches!(n.kind.as_str(), "component" | "card" | "modal" | "button" | "input" | "text" | "link" | "image") {
        let tx = b.x + 10;
        let ty = if matches!(n.kind.as_str(), "button" | "input") { b.y + 11 } else { b.y + 7 };
        cv.draw_text(tx, ty, &n.label, fg, 2, b.x + b.w.saturating_sub(8));
    }
    if highlight_id == Some(n.id.as_str()) {
        cv.stroke_rect(b.x.saturating_sub(2), b.y.saturating_sub(2), b.w + 4, b.h + 4, [245, 158, 11, 255]);
        cv.stroke_rect(b.x.saturating_sub(1), b.y.saturating_sub(1), b.w + 2, b.h + 2, [245, 158, 11, 255]);
    }
    for ch in &n.children {
        draw_node(cv, ch, highlight_id);
    }
}

pub fn render_ui_png(
    ir: &UiModuleIr, width: u32, height: u32, highlight_id: Option<&str>,
) -> (Vec<u8>, Vec<LayoutNode>) {
    let w = width.clamp(160, 2048);
    let h = height.clamp(120, 2048);
    let nodes = layout_ui_module(ir, w, h);
    let mut cv = Canvas::new(w, h, [7, 11, 20, 255]);
    cv.fill_rect(0, 0, w, 40, [11, 18, 32, 255]);
    cv.fill_rect(0, 40, w, 1, [30, 41, 59, 255]);
    let title = format!("HELONIUM UI HEADLESS SNAPSHOT - {}", ir.project_name);
    cv.draw_text(18, 13, &title, [34, 211, 238, 255], 2, w.saturating_sub(16));
    for n in &nodes {
        draw_node(&mut cv, n, highlight_id);
    }
    (encode_png_rgba(w, h, &cv.rgba), nodes)
}
