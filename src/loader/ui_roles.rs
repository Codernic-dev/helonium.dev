// SPDX-License-Identifier: Apache-2.0

use std::collections::BTreeMap;
use std::fs;
use std::path::Path;

use crate::coc::manifest_json::{get_field, get_obj, get_str};
use crate::rt::json::{parse_json_str, JsonVal};
use crate::span::FileRole;

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct UiComponentEntry {
    pub name: String,
    pub package: String,
    pub export_name: String,
    pub atomic_level: String,
}

#[derive(Clone, Debug, Default)]
pub struct UiProjectBundle {
    pub registry: UiRegistry,
    pub meta: crate::ast::UiAstMeta,
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct UiRegistry {
    pub design_system: String,
    pub component_library: String,
    pub tokens: BTreeMap<String, String>,
    pub components: BTreeMap<String, UiComponentEntry>,
}

pub fn classify_ui_suffix(fname: &str) -> Option<FileRole> {
    if fname.ends_with(".atom.hl") || fname.ends_with(".shared.hl") {
        Some(FileRole::UiShared)
    } else if fname.ends_with(".entity.hl") {
        Some(FileRole::UiEntity)
    } else if fname.ends_with(".feature.hl") || fname.ends_with(".molecule.hl") {
        Some(FileRole::UiFeature)
    } else if fname.ends_with(".widget.hl") || fname.ends_with(".organism.hl") {
        Some(FileRole::UiWidget)
    } else if fname.ends_with(".page.hl") || fname.ends_with(".template.hl") {
        Some(FileRole::UiPage)
    } else if fname.ends_with(".app.hl") {
        Some(FileRole::UiApp)
    } else {
        None
    }
}

fn dir_segment_to_ui_role(seg: &str) -> Option<FileRole> {
    match seg {
        "shared" | "atoms" => Some(FileRole::UiShared),
        "entities" => Some(FileRole::UiEntity),
        "features" | "molecules" => Some(FileRole::UiFeature),
        "widgets" | "organisms" => Some(FileRole::UiWidget),
        "pages" | "templates" => Some(FileRole::UiPage),
        "app" => Some(FileRole::UiApp),
        _ => None,
    }
}

pub fn classify_ui_dir(path: &Path) -> Option<FileRole> {
    let comps: Vec<&str> = path
        .components()
        .filter_map(|c| c.as_os_str().to_str())
        .collect();
    let has_ui_marker = comps.iter().any(|&c| {
        matches!(
            c,
            "ui" | "helonium-ui"
                | "frontend"
                | "atoms"
                | "molecules"
                | "organisms"
                | "templates"
                | "entities"
                | "features"
                | "widgets"
                | "pages"
        )
    });
    if !has_ui_marker {
        return None;
    }
    for seg in comps.iter().rev() {
        if let Some(role) = dir_segment_to_ui_role(seg) {
            return Some(role);
        }
    }
    None
}

pub fn extract_fsd_slice(path: &Path) -> Option<(FileRole, String)> {
    let comps: Vec<&str> = path
        .components()
        .filter_map(|c| c.as_os_str().to_str())
        .collect();
    for (idx, &seg) in comps.iter().enumerate() {
        if let Some(role) = dir_segment_to_ui_role(seg) {
            let next = comps.get(idx + 1).copied().unwrap_or("");
            let slice = next.trim_end_matches(".hl").to_string();
            return Some((role, slice));
        }
    }
    None
}

pub fn strip_ui_suffix(name: &str) -> &str {
    for suf in &[
        ".atom.hl",
        ".shared.hl",
        ".entity.hl",
        ".feature.hl",
        ".molecule.hl",
        ".widget.hl",
        ".organism.hl",
        ".page.hl",
        ".template.hl",
        ".app.hl",
    ] {
        if let Some(stem) = name.strip_suffix(suf) {
            return stem;
        }
    }
    name
}

pub fn apply_ui_cap_mask(role: FileRole, caps: u32) -> u32 {
    if !role.is_ui() {
        return caps;
    }
    if role == FileRole::UiApp {
        caps & !crate::coc::CAP_SYS
    } else {
        caps & crate::coc::CAP_UI
    }
}

pub fn load_ui_registry(project_root: &Path, rel_path: Option<&str>) -> UiRegistry {
    let candidate = rel_path
        .map(|r| project_root.join(r))
        .unwrap_or_else(|| project_root.join("ui-registry.json"));
    let Ok(raw) = fs::read_to_string(&candidate) else {
        return UiRegistry::default();
    };
    let Some(json) = parse_json_str(&raw) else {
        return UiRegistry::default();
    };
    parse_ui_registry_json(&json)
}

pub fn parse_ui_registry_json(json: &JsonVal) -> UiRegistry {
    let mut reg = UiRegistry {
        design_system: get_str(json, "design_system")
            .unwrap_or_else(|| "@codernic/design-system".to_string()),
        component_library: get_str(json, "component_library")
            .unwrap_or_else(|| "@codernic/ui-components".to_string()),
        tokens: BTreeMap::new(),
        components: BTreeMap::new(),
    };
    if let Some(toks) = get_obj(json, "tokens") {
        for (k, v) in toks {
            if let JsonVal::Str(s) = v {
                reg.tokens.insert(k.clone(), s.clone());
            }
        }
    }
    if let Some(comps) = get_obj(json, "components") {
        for (k, v) in comps {
            let entry = parse_component_entry(k, v, &reg.component_library);
            reg.components.insert(k.clone(), entry);
        }
    }
    reg
}

fn parse_component_entry(key: &str, val: &JsonVal, default_pkg: &str) -> UiComponentEntry {
    if let JsonVal::Str(sym) = val {
        return UiComponentEntry {
            name: key.to_string(),
            package: default_pkg.to_string(),
            export_name: sym.clone(),
            atomic_level: "atom".to_string(),
        };
    }
    let pkg = get_field(val, "package")
        .and_then(|v| if let JsonVal::Str(s) = v { Some(s.clone()) } else { None })
        .unwrap_or_else(|| default_pkg.to_string());
    let export_name = get_str(val, "export").unwrap_or_else(|| key.to_string());
    let atomic_level = get_str(val, "level").unwrap_or_else(|| "atom".to_string());
    UiComponentEntry {
        name: key.to_string(),
        package: pkg,
        export_name,
        atomic_level,
    }
}
