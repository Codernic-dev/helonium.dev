// SPDX-License-Identifier: Apache-2.0

use std::collections::{BTreeMap, BTreeSet};
use std::fmt::Write;
use crate::coc::manifest_json::{get_array, get_field, get_str};
use crate::loader::ui_roles::UiRegistry;
use crate::rt::json::{parse_json_str, JsonVal};
use super::blueprint_xml::parse_xml_blueprint;
use super::lower_types::{snake_to_pascal, to_kebab_case};

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct UiBlueprintProp {
    pub name: String,
    pub ty: String,
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct UiBlueprintNode {
    pub kind: String,
    pub attrs: BTreeMap<String, String>,
    pub children: Vec<UiBlueprintNode>,
}

impl UiBlueprintNode {
    pub fn attr(&self, keys: &[&str]) -> Option<&str> {
        keys.iter().find_map(|k| self.attrs.get(*k).map(String::as_str))
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct UiBlueprint {
    pub name: String,
    pub level: String,
    pub layer: String,
    pub slice: String,
    pub props: Vec<UiBlueprintProp>,
    pub requires: Option<String>,
    pub tree: UiBlueprintNode,
}

pub fn parse_blueprint_str(raw: &str) -> Result<UiBlueprint, String> {
    let trimmed = raw.trim();
    if trimmed.starts_with('<') {
        return parse_xml_blueprint(trimmed);
    }
    let val = parse_json_str(trimmed).ok_or("invalid JSON UI blueprint")?;
    let name = get_str(&val, "name").ok_or("blueprint JSON requires `name`")?;
    let level = get_str(&val, "level").unwrap_or_else(|| "organism".into());
    let layer = get_str(&val, "layer").unwrap_or_else(|| "widgets".into());
    let slice = get_str(&val, "slice").unwrap_or_default();
    let requires = get_str(&val, "requires");
    let mut props = Vec::new();
    if let Some(arr) = get_array(&val, "props") {
        for p in arr {
            if let (Some(pn), Some(pt)) = (get_str(p, "name"), get_str(p, "type")) {
                props.push(UiBlueprintProp { name: pn, ty: pt });
            }
        }
    }
    let tree_val = get_field(&val, "tree").ok_or("blueprint JSON requires `tree`")?;
    let tree = json_to_node(tree_val)?;
    Ok(UiBlueprint { name, level, layer, slice, props, requires, tree })
}

fn json_to_node(v: &JsonVal) -> Result<UiBlueprintNode, String> {
    let kind = get_str(v, "kind")
        .or_else(|| get_str(v, "brick").map(|_| "brick".into()))
        .or_else(|| get_str(v, "use").map(|_| "brick".into()))
        .ok_or("blueprint node requires `kind` or `brick`")?;
    let mut attrs = BTreeMap::new();
    for k in ["use", "brick", "text", "expr", "cond", "style", "color", "a11y", "aria-label", "href", "action", "on_click"] {
        if let Some(val) = get_str(v, k) {
            attrs.insert(k.to_string(), val);
        }
    }
    let mut children = Vec::new();
    if let Some(arr) = get_array(v, "children") {
        for ch in arr { children.push(json_to_node(ch)?); }
    }
    Ok(UiBlueprintNode { kind, attrs, children })
}

pub fn validate_blueprint_against_registry(
    bp: &UiBlueprint,
    reg: &UiRegistry,
) -> Result<Vec<String>, Vec<String>> {
    let mut errs = Vec::new();
    let mut bricks = BTreeSet::new();
    let pascal = snake_to_pascal(&bp.name);
    if reg.components.contains_key(&pascal) || reg.components.contains_key(&bp.name) {
        errs.push(format!(
            "O702 Anti-Reinvention: `{}` already exists in `{}` — compose `<brick use=\"{pascal}\" />` instead",
            bp.name, reg.component_library
        ));
    }
    validate_node(&bp.tree, reg, &mut bricks, &mut errs);
    if errs.is_empty() { Ok(bricks.into_iter().collect()) } else { Err(errs) }
}

fn validate_node(n: &UiBlueprintNode, reg: &UiRegistry, bricks: &mut BTreeSet<String>, errs: &mut Vec<String>) {
    if n.kind == "brick" {
        let Some(bname) = n.attr(&["use", "brick"]) else {
            errs.push("blueprint `brick` node missing `use`/`brick` name".into());
            return;
        };
        if reg.components.contains_key(bname) {
            bricks.insert(bname.to_string());
        } else {
            let sugg = suggest_bricks(bname, reg);
            errs.push(format!("O702 Unknown Brick: `{bname}` is not in ui-registry.json (available: {sugg})"));
        }
    }
    for s in [n.attr(&["text"]), n.attr(&["style"]), n.attr(&["color"])].into_iter().flatten() {
        if s.starts_with('#') || s.ends_with("px") || s.ends_with("rem") || s.contains("rgba(") {
            errs.push(format!("O703 Magic Styling forbidden in blueprint: `{s}`"));
        }
    }
    if matches!(n.kind.as_str(), "button" | "input" | "image" | "link" | "modal" | "brick")
        && n.attr(&["a11y", "aria-label"]).unwrap_or("").is_empty()
    {
        errs.push(format!("O706 Accessibility Contract: `<{}>` requires non-empty `a11y` label", n.kind));
    }
    for ch in &n.children { validate_node(ch, reg, bricks, errs); }
}

fn suggest_bricks(query: &str, reg: &UiRegistry) -> String {
    let ql = query.to_ascii_lowercase();
    let mut hits: Vec<&str> = reg.components.keys()
        .filter(|k| { let kl = k.to_ascii_lowercase(); kl.contains(&ql) || ql.contains(&kl) })
        .map(String::as_str).take(5).collect();
    if hits.is_empty() {
        hits = reg.components.keys().map(String::as_str).take(5).collect();
    }
    if hits.is_empty() { "none (run `helo ui sync-registry`)".into() } else { hits.join(", ") }
}

pub fn assemble_blueprint_to_helo(bp: &UiBlueprint, reg: &UiRegistry) -> Result<String, Vec<String>> {
    let used_bricks = validate_blueprint_against_registry(bp, reg)?;
    let (lb, rb) = ('\x7b', '\x7d');
    let fn_name = to_kebab_case(&bp.name).replace('-', "_");
    let props_name = format!("{}Props", snake_to_pascal(&fn_name));
    let mut s = String::from("use helo_ui::tokens::*;\nuse helo_ui::node::*;\n\n");
    for b in &used_bricks {
        let entry = &reg.components[b];
        let bfn = to_kebab_case(b).replace('-', "_");
        let _ = writeln!(s, "#[extern_component(pkg = \"{}\", symbol = \"{}\")]\npub fn brick_{bfn}() -> i64 {lb} 0 {rb}", entry.package, entry.export_name);
    }
    let fields: Vec<String> = bp.props.iter().map(|p| format!("pub {}: {}", p.name, p.ty)).collect();
    let _ = writeln!(s, "\npub struct {props_name} {lb} {} {rb}\n", fields.join(", "));
    let req = bp.requires.as_deref().map(|r| format!(" requires {r}")).unwrap_or_default();
    let _ = writeln!(s, "#[component({})]\npub fn {fn_name}(props: {props_name}) -> VNode{req} {lb}", bp.level);
    let _ = writeln!(s, "  {}", emit_node_hl(&bp.tree));
    let _ = writeln!(s, "{rb}");
    Ok(s)
}

fn emit_node_hl(n: &UiBlueprintNode) -> String {
    let style = n.attr(&["style"]).unwrap_or("plain");
    let color = n.attr(&["color"]).unwrap_or("Neutral900");
    let label = n.attr(&["expr", "cond"]).map(str::to_string).unwrap_or_else(|| format!("\"{}\"", n.attr(&["text"]).unwrap_or("")));
    let a11y = n.attr(&["a11y", "aria-label"]).unwrap_or("Action");
    match n.kind.as_str() {
        "brick" => format!("extern_mount(\"{}\", \"{a11y}\")", n.attr(&["use", "brick"]).unwrap_or("Brick")),
        "stack" | "row" => emit_container_hl(&n.kind, style, &n.children),
        "card" => format!("card(StyleSpec::{style}(), {})", n.children.first().map(emit_node_hl).unwrap_or_else(|| "slot(\"empty\")".into())),
        "modal" => format!("modal({label}, A11yProps::label(\"{a11y}\"), {})", n.children.first().map(emit_node_hl).unwrap_or_else(|| "slot(\"body\")".into())),
        "cond" => format!("if {} {{ {} }} else {{ {} }}", n.attr(&["expr", "cond"]).unwrap_or("true"),
            n.children.first().map(emit_node_hl).unwrap_or_else(|| "slot(\"then\")".into()),
            n.children.get(1).map(emit_node_hl).unwrap_or_else(|| "slot(\"else\")".into())),
        "text" | "badge" => format!("{}({label}, ColorToken::{color})", n.kind),
        "slot" => format!("slot({label})"),
        "button" => match n.attr(&["action", "on_click"]) {
            Some(act) => format!("button_action({label}, \"{act}\", A11yProps::label(\"{a11y}\"))"),
            None => format!("button({label}, A11yProps::label(\"{a11y}\"))"),
        },
        "input" => match n.attr(&["action", "on_click"]) {
            Some(fld) => format!("input_bound({label}, \"{fld}\", A11yProps::label(\"{a11y}\"))"),
            None => format!("input({label}, A11yProps::label(\"{a11y}\"))"),
        },
        "image" => format!("image({label}, A11yProps::image(\"{a11y}\"))"),
        "link" => format!("link({label}, \"{}\", A11yProps::label(\"{a11y}\"))", n.attr(&["href"]).unwrap_or("#")),
        _ => format!("text({label}, ColorToken::{color})"),
    }
}

fn emit_container_hl(base: &str, style: &str, ch: &[UiBlueprintNode]) -> String {
    let args: Vec<String> = ch.iter().take(3).map(emit_node_hl).collect();
    let cname = match (base, args.len()) {
        ("stack", 2) => "stack2", ("stack", 3) => "stack3", ("row", 2) => "row2", _ => base,
    };
    if args.is_empty() { format!("{base}(StyleSpec::{style}(), slot(\"empty\"))") }
    else { format!("{cname}(StyleSpec::{style}(), {})", args.join(", ")) }
}
