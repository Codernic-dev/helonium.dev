// SPDX-License-Identifier: Apache-2.0

use std::collections::{BTreeMap, BTreeSet};
use std::fmt::Write;
use crate::ui_ir::lower_types::{snake_to_pascal, to_kebab_case};
use crate::ui_ir::{UiComponentIr, UiModuleIr, UiNodeIr};

pub fn collect_component_imports(ir: &UiModuleIr, comp: &UiComponentIr) -> String {
    let mut ext_by_pkg: BTreeMap<&str, BTreeSet<&str>> = BTreeMap::new();
    let mut local_calls: BTreeSet<&str> = BTreeSet::new();
    walk_node(&comp.root, ir, &mut ext_by_pkg, &mut local_calls);
    let mut out = String::new();
    for (pkg, syms) in ext_by_pkg {
        let list: Vec<&str> = syms.into_iter().collect();
        let _ = writeln!(out, "import {{ {} }} from \"{pkg}\";", list.join(", "));
    }
    for cname in local_calls {
        let pascal = snake_to_pascal(cname);
        if let Some(target) = ir.components.iter().find(|c| c.name == pascal) {
            let _ = writeln!(
                out,
                "import {{ {} }} from \"../../{}/{}/{}\";",
                target.name, target.location.fsd_layer, target.kebab_name, target.kebab_name
            );
        }
    }
    out
}

fn walk_node<'a>(
    node: &'a UiNodeIr,
    ir: &'a UiModuleIr,
    exts: &mut BTreeMap<&'a str, BTreeSet<&'a str>>,
    locals: &mut BTreeSet<&'a str>,
) {
    if node.kind == "extern" {
        if let Some(sym) = node.extern_ref.as_deref().map(|s| s.trim_matches('"')) {
            if let Some(ex) = ir.externs.iter().find(|e| e.symbol == sym) {
                exts.entry(ex.pkg.as_str()).or_default().insert(ex.symbol.as_str());
            } else if let Some(entry) = ir.registry.components.get(sym) {
                exts.entry(entry.package.as_str()).or_default().insert(entry.export_name.as_str());
            }
        }
    } else if node.kind == "component_call" {
        if let Some(t) = node.text_expr.as_deref() {
            locals.insert(t);
        }
    }
    for ch in &node.children { walk_node(ch, ir, exts, locals); }
    for arm in &node.arms { walk_node(&arm.node, ir, exts, locals); }
}

pub fn render_extern_or_call_jsx(ir: &UiModuleIr, node: &UiNodeIr, indent: usize) -> Option<String> {
    let pad = " ".repeat(indent);
    if node.kind == "extern" {
        let sym = node.extern_ref.as_deref().unwrap_or("\"ExternWidget\"").trim_matches('"');
        let label = node.a11y_label.as_deref().unwrap_or("\"extern\"");
        let is_imported = ir.externs.iter().any(|e| e.symbol == sym)
            || ir.registry.components.contains_key(sym);
        if is_imported && sym.chars().next().is_some_and(|c| c.is_ascii_uppercase()) {
            return Some(format!("{pad}<{sym} data-helo-extern={{\"{sym}\"}} aria-label={{{label}}} />"));
        }
        return Some(format!("{pad}<div data-helo-extern={{\"{sym}\"}} aria-label={{{label}}} />"));
    }
    if node.kind == "component_call" {
        let raw = node.text_expr.as_deref().unwrap_or("Component");
        let pascal = snake_to_pascal(raw);
        if ir.components.iter().any(|c| c.name == pascal) {
            let attrs: Vec<String> = node.styles.iter().filter_map(|(k, v)| {
                k.strip_prefix("prop:").map(|p| format!("{p}={{{}}}", v.replace(".len()", ".length")))
            }).collect();
            let prop_str = if attrs.is_empty() { String::new() } else { format!(" {}", attrs.join(" ")) };
            return Some(format!("{pad}<{pascal}{prop_str} />"));
        }
        let kebab = to_kebab_case(raw);
        return Some(format!("{pad}<span data-helo-kind=\"component_call\" data-helo-ref=\"{kebab}\">{{\"{raw}\"}}</span>"));
    }
    None
}

pub fn format_style_and_events(node: &UiNodeIr) -> (String, String) {
    let mut style_attr = String::new();
    let mut ev_attr = String::new();
    let style_tokens: Vec<String> = node.styles.iter()
        .filter(|(k, _)| !k.starts_with("prop:") && k != "action" && k != "on_change")
        .map(|(k, v)| format!("{k}:{v}"))
        .collect();
    if !style_tokens.is_empty() {
        style_attr = format!(" data-helo-style=\"{}\" data-helo-token={{tokens[\"default\"] ?? \"\"}}", style_tokens.join(";"));
    }
    for (k, v) in &node.styles {
        let clean = v.trim_matches('"');
        if k == "action" {
            let _ = write!(ev_attr, " onClick={{() => void \"{clean}\"}}");
        } else if k == "on_change" {
            let _ = write!(ev_attr, " onChange={{() => void \"{clean}\"}}");
        }
    }
    (style_attr, ev_attr)
}

pub fn render_pkg_shims(ir: &UiModuleIr) -> String {
    let mut pkg_syms: BTreeMap<&str, BTreeSet<&str>> = BTreeMap::new();
    for ex in &ir.externs { pkg_syms.entry(ex.pkg.as_str()).or_default().insert(ex.symbol.as_str()); }
    for c in ir.registry.components.values() { pkg_syms.entry(c.package.as_str()).or_default().insert(c.export_name.as_str()); }
    let mut out = String::new();
    for (pkg, syms) in pkg_syms {
        let _ = writeln!(out, "declare module \"{pkg}\" {{");
        if pkg == ir.registry.component_library {
            out.push_str("  export const RegisteredPrimitives: Record<string, (props: Record<string, unknown>) => React.JSX.Element>;\n");
        }
        for sym in syms {
            let _ = writeln!(out, "  export function {sym}(props: Record<string, unknown>): React.JSX.Element;");
        }
        out.push_str("}\n");
    }
    out
}
