// SPDX-License-Identifier: Apache-2.0

use std::fmt::Write;
use crate::ui_ir::{UiComponentIr, UiModuleIr, UiNodeIr};
use super::react_redux::emit_shared_ts_files;
use super::react_ts_imports::{collect_component_imports, format_style_and_events, render_extern_or_call_jsx};

const LB: char = '\x7b';
const RB: char = '\x7d';

pub fn emit_react_ts_files(ir: &UiModuleIr) -> Vec<(String, String)> {
    let mut files = emit_shared_ts_files(ir);
    for comp in &ir.components {
        let dir = format!("{}/{}", comp.location.fsd_layer, comp.kebab_name);
        let types_path = format!("{}/{}.types.ts", dir, comp.kebab_name);
        let tsx_path = format!("{}/{}.tsx", dir, comp.kebab_name);
        files.push((types_path, render_component_types(comp)));
        files.push((tsx_path, render_component_tsx(ir, comp)));
    }
    files
}

fn render_component_types(comp: &UiComponentIr) -> String {
    let props_name = comp.props_name.as_deref().unwrap_or("EmptyProps");
    let mut s = String::new();
    if comp.props_fields.iter().any(|f| f.ts_ty.contains("AsyncState<")) {
        s.push_str("import type { AsyncState } from \"../../shared/async-state.types\";\n\n");
    }
    let _ = writeln!(s, "export interface {props_name} {LB}");
    for f in &comp.props_fields {
        let _ = writeln!(s, "  readonly {}: {};", f.name, f.ts_ty);
    }
    let _ = writeln!(s, "{RB}");
    s
}

fn render_component_tsx(ir: &UiModuleIr, comp: &UiComponentIr) -> String {
    let mut s = String::new();
    if let Some(pn) = comp.props_name.as_deref() {
        let _ = writeln!(s, "import type {LB} {pn} {RB} from \"./{}.types\";", comp.kebab_name);
    }
    let _ = writeln!(s, "import {LB} tokens {RB} from \"{}\";", ir.registry.design_system);
    let extra_imports = collect_component_imports(ir, comp);
    if !extra_imports.is_empty() { s.push_str(&extra_imports); }
    s.push('\n');
    let sig_param = match comp.props_name.as_deref() {
        Some(pn) if comp.props_fields.is_empty() => format!("_props: {pn}"),
        Some(pn) => format!("props: {pn}"),
        None => String::new(),
    };
    let _ = writeln!(s, "export const {} = function({sig_param}): React.JSX.Element {LB}", comp.name);
    if let Some(req) = &comp.requires_expr {
        let js_req = translate_expr_to_ts(req);
        let _ = writeln!(s, "  if (!({js_req})) {LB} throw new Error(\"Contract requires failed in {}\"); {RB}", comp.name);
    }
    s.push_str("  void tokens;\n");
    let mut cur = &comp.root;
    while cur.kind == "let" {
        if let Some((lhs, rhs)) = cur.text_expr.as_deref().and_then(|e| e.split_once('=')) {
            let _ = writeln!(s, "  const {lhs} = {};", translate_expr_to_ts(rhs));
        }
        if let Some(ch) = cur.children.first() { cur = ch; } else { break; }
    }
    let body = render_node_jsx(ir, cur, 4);
    let wrapped = if matches!(cur.kind.as_str(), "match" | "cond") {
        format!("    <>\n{body}\n    </>")
    } else {
        body
    };
    let _ = writeln!(s, "  return (\n{wrapped}\n  );\n{RB};");
    s
}

fn render_node_jsx(ir: &UiModuleIr, node: &UiNodeIr, indent: usize) -> String {
    let pad = " ".repeat(indent);
    if let Some(custom) = render_extern_or_call_jsx(ir, node, indent) {
        return custom;
    }
    match node.kind.as_str() {
        "stack" | "row" | "card" | "modal" => render_container_jsx(ir, node, indent),
        "match" => render_match_jsx(ir, node, indent),
        "cond" => render_cond_jsx(ir, node, indent),
        "button" | "input" | "link" | "image" => render_interactive_jsx(node, indent),
        _ => {
            let txt = node.text_expr.as_deref().map(translate_expr_to_ts).unwrap_or_else(|| "\"\"".into());
            let (st, _) = format_style_and_events(node);
            format!("{pad}<span data-helo-kind=\"{}\"{st}>{LB}{txt}{RB}</span>", node.kind)
        }
    }
}

fn render_container_jsx(ir: &UiModuleIr, node: &UiNodeIr, indent: usize) -> String {
    let pad = " ".repeat(indent);
    let tag = if node.kind == "card" { "section" } else { "div" };
    let role = node.a11y_role.as_deref().map(|r| format!(" role=\"{r}\"")).unwrap_or_default();
    let label = node.a11y_label.as_deref().map(|l| format!(" aria-label={LB}{}{RB}", translate_expr_to_ts(l))).unwrap_or_default();
    let (st, _) = format_style_and_events(node);
    if node.children.is_empty() {
        return format!("{pad}<{tag} data-helo-layout=\"{}\"{role}{label}{st} />", node.kind);
    }
    let inner: Vec<String> = node.children.iter().map(|c| render_node_jsx(ir, c, indent + 2)).collect();
    format!("{pad}<{tag} data-helo-layout=\"{}\"{role}{label}{st}>\n{}\n{pad}</{tag}>", node.kind, inner.join("\n"))
}

fn render_interactive_jsx(node: &UiNodeIr, indent: usize) -> String {
    let pad = " ".repeat(indent);
    let txt = node.text_expr.as_deref().map(translate_expr_to_ts).unwrap_or_else(|| "\"\"".into());
    let a11y = node.a11y_label.as_deref().map(translate_expr_to_ts).unwrap_or_else(|| "\"action\"".into());
    let (st, ev) = format_style_and_events(node);
    match node.kind.as_str() {
        "button" => format!("{pad}<button type=\"button\" aria-label={LB}{a11y}{RB}{st}{ev}>{LB}{txt}{RB}</button>"),
        "input" => format!("{pad}<input type=\"text\" placeholder={LB}{txt}{RB} aria-label={LB}{a11y}{RB}{st}{ev} />"),
        "image" => format!("{pad}<img src={LB}{txt}{RB} alt={LB}{a11y}{RB}{st} />"),
        _ => format!("{pad}<a href=\"#\" aria-label={LB}{a11y}{RB}{st}>{LB}{txt}{RB}</a>"),
    }
}

fn render_match_jsx(ir: &UiModuleIr, node: &UiNodeIr, indent: usize) -> String {
    let pad = " ".repeat(indent);
    let scrut = node.text_expr.as_deref().map(translate_expr_to_ts).unwrap_or_else(|| "state".into());
    let mut out = format!("{pad}{LB}(() => {LB}\n{pad}  switch ({scrut}.kind) {LB}\n");
    for arm in &node.arms {
        let kind_lit = arm.variant.to_ascii_lowercase();
        let child = render_node_jsx(ir, &arm.node, indent + 6);
        if let Some(bind) = &arm.binding {
            let bp = if kind_lit == "failed" { "error" } else { "value" };
            let _ = writeln!(out, "{pad}    case \"{kind_lit}\": {LB} const {bind} = {scrut}.{bp}; void {bind}; return (\n{child}\n{pad}    ); {RB}");
        } else {
            let _ = writeln!(out, "{pad}    case \"{kind_lit}\": return (\n{child}\n{pad}    );");
        }
    }
    let _ = write!(out, "{pad}  {RB}\n{pad}{RB})(){RB}");
    out
}

fn render_cond_jsx(ir: &UiModuleIr, node: &UiNodeIr, indent: usize) -> String {
    let pad = " ".repeat(indent);
    let cond = node.text_expr.as_deref().map(translate_expr_to_ts).unwrap_or_else(|| "true".into());
    let then_jsx = node.children.first().map(|c| render_node_jsx(ir, c, indent + 2)).unwrap_or_else(|| format!("{pad}  <span />"));
    let else_jsx = node.children.get(1).map(|c| render_node_jsx(ir, c, indent + 2)).unwrap_or_else(|| format!("{pad}  null"));
    format!("{pad}{LB}{cond} ? (\n{then_jsx}\n{pad}) : (\n{else_jsx}\n{pad}){RB}")
}

fn translate_expr_to_ts(raw: &str) -> String {
    raw.replace(".len()", ".length")
}
