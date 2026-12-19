// SPDX-License-Identifier: Apache-2.0

use crate::rt::json::escape_json_string;
use crate::ui_ir::{UiComponentIr, UiModuleIr, UiNodeIr};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Bounds {
    pub x: u32,
    pub y: u32,
    pub w: u32,
    pub h: u32,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct LayoutNode {
    pub id: String,
    pub kind: String,
    pub label: String,
    pub role: String,
    pub focusable: bool,
    pub bounds: Bounds,
    pub children: Vec<LayoutNode>,
}

fn clean_label(node: &UiNodeIr) -> String {
    if let Some(a11y) = &node.a11y_label {
        let s = a11y.trim_matches('"').trim();
        if !s.is_empty() { return s.to_string(); }
    }
    if let Some(txt) = &node.text_expr {
        let s = txt.trim_matches('"').trim();
        if !s.is_empty() { return s.to_string(); }
    }
    node.extern_ref.clone().unwrap_or_else(|| node.kind.clone())
}

fn default_role(kind: &str) -> &'static str {
    match kind {
        "button" => "button", "input" => "textbox", "link" => "link",
        "image" => "img", "modal" => "dialog", "text" => "text", _ => "group",
    }
}

fn effective_children(node: &UiNodeIr) -> Vec<&UiNodeIr> {
    if !node.children.is_empty() { return node.children.iter().collect(); }
    node.arms.first().map(|a| vec![&a.node]).unwrap_or_default()
}

fn layout_row(children: &[&UiNodeIr], id_prefix: &str, x: u32, y: u32, w: u32, pad: u32, gap: u32) -> (Vec<LayoutNode>, u32) {
    let inner_w = w.saturating_sub(pad * 2).max(40);
    let cnt = children.len() as u32;
    let cell_w = (inner_w.saturating_sub(gap * (cnt - 1))) / cnt;
    let (mut laid, mut max_h) = (Vec::with_capacity(children.len()), 36u32);
    for (i, ch) in children.iter().enumerate() {
        let ln = layout_node(ch, &format!("{id_prefix}.{i}"), x + pad + (i as u32) * (cell_w + gap), y + pad, cell_w);
        max_h = max_h.max(ln.bounds.h);
        laid.push(ln);
    }
    (laid, y + pad + max_h + pad)
}

fn layout_col(children: &[&UiNodeIr], id_prefix: &str, x: u32, y: u32, w: u32, pad: u32, gap: u32, header_h: u32) -> (Vec<LayoutNode>, u32) {
    let inner_w = w.saturating_sub(pad * 2).max(40);
    let (mut laid, mut cur_y) = (Vec::with_capacity(children.len()), y + pad + header_h);
    for (i, ch) in children.iter().enumerate() {
        let ln = layout_node(ch, &format!("{id_prefix}.{i}"), x + pad, cur_y, inner_w);
        cur_y += ln.bounds.h + gap;
        laid.push(ln);
    }
    (laid, cur_y.saturating_sub(gap) + pad)
}

fn layout_node(node: &UiNodeIr, id_prefix: &str, x: u32, y: u32, w: u32) -> LayoutNode {
    let kind = if node.kind == "let" { "stack" } else { node.kind.as_str() };
    let pad = if matches!(kind, "card" | "modal") { 16 } else { 8 };
    let raw_children = effective_children(node);
    let (laid, end_y) = if kind == "row" && !raw_children.is_empty() {
        layout_row(&raw_children, id_prefix, x, y, w, pad, 10)
    } else if !raw_children.is_empty() {
        let hdr = if matches!(kind, "card" | "modal") { 22 } else { 0 };
        layout_col(&raw_children, id_prefix, x, y, w, pad, 10, hdr)
    } else {
        let lh = match kind { "button" | "input" => 36, "image" => 96, "text" | "link" => 24, _ => 32 };
        (Vec::new(), y + lh)
    };
    LayoutNode {
        id: id_prefix.to_string(),
        kind: kind.to_string(),
        label: clean_label(node),
        role: node.a11y_role.clone().unwrap_or_else(|| default_role(kind).to_string()),
        focusable: matches!(kind, "button" | "input" | "link"),
        bounds: Bounds { x, y, w, h: end_y.saturating_sub(y).max(24) },
        children: laid,
    }
}

pub fn layout_ui_module(ir: &UiModuleIr, width: u32, height: u32) -> Vec<LayoutNode> {
    let margin = 24u32;
    let inner_w = width.saturating_sub(margin * 2).max(160);
    let mut y = margin + 44;
    let mut out = Vec::with_capacity(ir.components.len());
    for (i, comp) in ir.components.iter().enumerate() {
        if y >= height.saturating_sub(24) { break; }
        let cn = layout_component(comp, i, margin, y, inner_w);
        y += cn.bounds.h + 18;
        out.push(cn);
    }
    out
}

fn layout_component(comp: &UiComponentIr, idx: usize, x: u32, y: u32, w: u32) -> LayoutNode {
    let inner = layout_node(&comp.root, &format!("c{idx}"), x + 12, y + 32, w.saturating_sub(24));
    LayoutNode {
        id: format!("comp:{}:{}", comp.atomic_kind, comp.kebab_name),
        kind: "component".to_string(),
        label: format!("{} ({})", comp.name, comp.atomic_kind),
        role: "region".to_string(),
        focusable: false,
        bounds: Bounds { x, y, w, h: inner.bounds.h + 44 },
        children: vec![inner],
    }
}

pub fn hit_test(nodes: &[LayoutNode], px: u32, py: u32) -> Option<&LayoutNode> {
    for n in nodes.iter().rev() {
        let b = n.bounds;
        if px >= b.x && px <= b.x + b.w && py >= b.y && py <= b.y + b.h {
            return hit_test(&n.children, px, py).or(Some(n));
        }
    }
    None
}

pub fn find_by_target<'a>(nodes: &'a [LayoutNode], target: &str) -> Option<&'a LayoutNode> {
    let t = target.to_ascii_lowercase();
    for n in nodes {
        if n.id.to_ascii_lowercase() == t || n.label.to_ascii_lowercase().contains(&t) {
            if let Some(ch) = find_by_target(&n.children, target).filter(|c| c.focusable) {
                return Some(ch);
            }
            return Some(n);
        }
        if let Some(ch) = find_by_target(&n.children, target) { return Some(ch); }
    }
    None
}

fn node_to_json(n: &LayoutNode) -> String {
    let ch: Vec<String> = n.children.iter().map(node_to_json).collect();
    let b = n.bounds;
    format!(
        "{{\"id\":\"{}\",\"kind\":\"{}\",\"label\":\"{}\",\"role\":\"{}\",\"focusable\":{},\"bounds\":{{\"x\":{},\"y\":{},\"w\":{},\"h\":{}}},\"children\":[{}]}}",
        escape_json_string(&n.id), escape_json_string(&n.kind), escape_json_string(&n.label),
        escape_json_string(&n.role), n.focusable, b.x, b.y, b.w, b.h, ch.join(",")
    )
}

pub fn render_layout_tree_json(project: &str, nodes: &[LayoutNode], hit: Option<&LayoutNode>, width: u32, height: u32) -> String {
    let arr: Vec<String> = nodes.iter().map(node_to_json).collect();
    let hit_json = hit.map_or_else(|| "null".to_string(), |n| format!(
        "{{\"id\":\"{}\",\"label\":\"{}\",\"role\":\"{}\",\"focusable\":{}}}",
        escape_json_string(&n.id), escape_json_string(&n.label), escape_json_string(&n.role), n.focusable
    ));
    format!(
        "{{\"ok\":true,\"renderer\":\"helo-headless-v1\",\"project\":\"{}\",\"viewport\":{{\"width\":{},\"height\":{}}},\"hit\":{},\"elements\":[{}]}}",
        escape_json_string(project), width, height, hit_json, arr.join(",")
    )
}
