// SPDX-License-Identifier: Apache-2.0

use crate::rt::json::JsonVal;
use super::manifest_json::{get_field, get_str};

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct UiManifestConfig {
    pub backbone_dir: String,
    pub out_dir: String,
    pub target: String,
    pub emitter: Option<String>,
    pub design_system: String,
    pub component_library: String,
    pub registry: String,
}

impl Default for UiManifestConfig {
    fn default() -> Self {
        Self {
            backbone_dir: "ui".to_string(),
            out_dir: "src/generated-ui".to_string(),
            target: "react-ts".to_string(),
            emitter: None,
            design_system: "@codernic/design-system".to_string(),
            component_library: "@codernic/ui-components".to_string(),
            registry: "ui-registry.json".to_string(),
        }
    }
}

pub fn parse_frontend_config(json: &JsonVal) -> Option<UiManifestConfig> {
    let fe = get_field(json, "frontend")?;
    let def = UiManifestConfig::default();
    Some(UiManifestConfig {
        backbone_dir: get_str(fe, "backbone_dir").unwrap_or(def.backbone_dir),
        out_dir: get_str(fe, "out_dir").unwrap_or(def.out_dir),
        target: get_str(fe, "target").unwrap_or(def.target),
        emitter: get_str(fe, "emitter").filter(|s| !s.is_empty()),
        design_system: get_str(fe, "design_system").unwrap_or(def.design_system),
        component_library: get_str(fe, "component_library").unwrap_or(def.component_library),
        registry: get_str(fe, "registry").unwrap_or(def.registry),
    })
}
