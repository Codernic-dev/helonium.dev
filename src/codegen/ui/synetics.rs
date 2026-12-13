// SPDX-License-Identifier: Apache-2.0

use std::fmt::Write;
use crate::ui_ir::{UiComponentIr, UiEffectPortIr, UiModuleIr, UiNodeIr, UiStateMachineIr};

const LB: char = '\x7b';
const RB: char = '\x7d';

pub fn emit_synetics_files(ir: &UiModuleIr) -> Vec<(String, String)> {
    let mut files = Vec::new();
    for comp in &ir.components {
        let dir = format!("{}/{}", comp.location.fsd_layer, comp.kebab_name);
        files.push((format!("{}/{}.types.ts", dir, comp.kebab_name), render_syn_types(comp)));
        files.push((format!("{}/{}.syn", dir, comp.kebab_name), render_syn_component(ir, comp)));
    }
    for sm in &ir.state_machines {
        let rel = format!("{}/{}/{}.signal.ts", sm.fsd_layer, sm.kebab_name, sm.kebab_name);
        files.push((rel, render_syn_signal_store(sm)));
    }
    for ep in &ir.effect_ports {
        let rel = format!("{}/{}/{}.resource.ts", ep.fsd_layer, ep.kebab_name, ep.kebab_name);
        files.push((rel, render_syn_resource(ep)));
    }
    files
}

fn render_syn_types(comp: &UiComponentIr) -> String {
    let props_name = comp.props_name.as_deref().unwrap_or("EmptyProps");
    let mut s = String::new();
    let _ = writeln!(s, "export interface {props_name} {LB}");
    for f in &comp.props_fields {
        let _ = writeln!(s, "  readonly {}: {};", f.name, f.ts_ty);
    }
    let _ = writeln!(s, "{RB}");
    s
}

fn render_syn_component(ir: &UiModuleIr, comp: &UiComponentIr) -> String {
    let mut s = String::new();
    s.push_str("import { createSignal } from '@synetics/synetics.dev';\n");
    let ds = if ir.registry.design_system.contains("synetics") {
        ir.registry.design_system.as_str()
    } else {
        "@synetics/design-tokens"
    };
    let _ = writeln!(s, "import {LB} colorTokens, spacingTokens {RB} from '{ds}';");
    if let Some(pn) = comp.props_name.as_deref() {
        let _ = writeln!(s, "import type {LB} {pn} {RB} from './{}.types';\n", comp.kebab_name);
        let _ = writeln!(s, "export component {}(props: {pn}) {LB}", comp.name);
    } else {
        let _ = writeln!(s, "\nexport component {}() {LB}", comp.name);
    }
    s.push_str("  const [ready] = createSignal(true);\n");
    s.push_str("  void ready; void colorTokens; void spacingTokens;\n");
    let mut cur = &comp.root;
    while cur.kind == "let" {
        if let Some((lhs, rhs)) = cur.text_expr.as_deref().and_then(|e| e.split_once('=')) {
            let _ = writeln!(s, "  const {lhs} = {};", rhs.replace(".len()", ".length"));
        }
        if let Some(ch) = cur.children.first() { cur = ch; } else { break; }
    }
    let body = render_syn_jsx(cur, 4);
    let _ = writeln!(s, "  return (\n{body}\n  );\n{RB}");
    s
}

fn render_syn_jsx(node: &UiNodeIr, indent: usize) -> String {
    let pad = " ".repeat(indent);
    match node.kind.as_str() {
        "stack" | "row" | "card" | "modal" => {
            let inner: Vec<String> = node.children.iter().map(|c| render_syn_jsx(c, indent + 2)).collect();
            if inner.is_empty() {
                format!("{pad}<div data-syn-layout=\"{}\" />", node.kind)
            } else {
                format!("{pad}<div data-syn-layout=\"{}\">\n{}\n{pad}</div>", node.kind, inner.join("\n"))
            }
        }
        "button" | "input" | "link" | "image" => render_syn_interactive(node, &pad),
        "extern" => {
            let sym = node.extern_ref.as_deref().unwrap_or("\"ExternWidget\"").trim_matches('"');
            let a11y = node.a11y_label.as_deref().unwrap_or("\"extern\"");
            format!("{pad}<div data-syn-extern=\"{sym}\" aria-label={LB}{a11y}{RB} />")
        }
        "cond" => {
            let cond = node.text_expr.as_deref().unwrap_or("true").replace(".len()", ".length");
            let t = node.children.first().map(|c| render_syn_jsx(c, indent + 2)).unwrap_or_else(|| format!("{pad}  <span />"));
            let e = node.children.get(1).map(|c| render_syn_jsx(c, indent + 2)).unwrap_or_else(|| format!("{pad}  null"));
            format!("{pad}{LB}{cond} ? (\n{t}\n{pad}) : (\n{e}\n{pad}){RB}")
        }
        "match" => {
            let scrut = node.text_expr.as_deref().unwrap_or("state").replace(".len()", ".length");
            let mut arms_str = String::new();
            for arm in &node.arms {
                let kind_lit = arm.variant.to_ascii_lowercase();
                let child = render_syn_jsx(&arm.node, indent + 4);
                let _ = writeln!(arms_str, "{pad}  /* case {kind_lit} */\n{child}");
            }
            format!("{pad}<div data-syn-match=\"{scrut}\">\n{arms_str}{pad}</div>")
        }
        _ => {
            let txt = node.text_expr.as_deref().unwrap_or("\"\"");
            format!("{pad}<span data-syn-kind=\"{}\">{LB}{txt}{RB}</span>", node.kind)
        }
    }
}

fn render_syn_interactive(node: &UiNodeIr, pad: &str) -> String {
    let txt = node.text_expr.as_deref().unwrap_or("\"\"");
    let a11y = node.a11y_label.as_deref().unwrap_or("\"action\"");
    match node.kind.as_str() {
        "button" => format!("{pad}<button aria-label={LB}{a11y}{RB}>{LB}{txt}{RB}</button>"),
        "input" => format!("{pad}<input placeholder={LB}{txt}{RB} aria-label={LB}{a11y}{RB} />"),
        "image" => format!("{pad}<img src={LB}{txt}{RB} alt={LB}{a11y}{RB} />"),
        _ => format!("{pad}<a href=\"#\" aria-label={LB}{a11y}{RB}>{LB}{txt}{RB}</a>"),
    }
}

fn render_syn_signal_store(sm: &UiStateMachineIr) -> String {
    let mut s = String::new();
    s.push_str("import { createSignal } from '@synetics/synetics.dev';\n\n");
    let _ = writeln!(s, "export function create{}Store() {LB}", sm.name);
    let _ = writeln!(s, "  const [state, setState] = createSignal<string>(\"{}\");", sm.kebab_name);
    let _ = writeln!(s, "  return {LB} state, setState {RB} as const;\n{RB}");
    s
}

fn render_syn_resource(ep: &UiEffectPortIr) -> String {
    let mut s = String::new();
    let _ = writeln!(s, "export interface {}Resource {LB}", ep.name);
    for m in &ep.methods {
        let params: Vec<String> = m.params.iter().map(|p| format!("{}: {}", p.name, p.ts_ty)).collect();
        let _ = writeln!(s, "  readonly {}: ({}) => Promise<{}>;", m.name, params.join(", "), m.ret_ts_ty);
    }
    let _ = writeln!(s, "{RB}");
    s
}
