// SPDX-License-Identifier: Apache-2.0

pub mod antidrift;
pub mod layers;
pub mod state_hygiene;
pub mod styling_a11y;

use crate::loader::{BuildMode, LoadedProject};
use crate::sema::CheckedProgram;
use crate::span::Diagnostic;

pub fn check_ui_oracles(
    project: &LoadedProject,
    checked: &CheckedProgram,
    diags: &mut Vec<Diagnostic>,
) {
    let has_ui_files = project.source_map.files.iter().any(|f| f.role.is_ui());
    let has_fe_cfg = project
        .coc_manifest
        .as_ref()
        .and_then(|m| m.frontend.as_ref())
        .is_some();
    if !has_ui_files && project.ui.meta.is_empty() && !has_fe_cfg {
        return;
    }

    layers::check_o701_fsd_layers(project, diags);
    layers::check_o702_dom_and_reinvention(project, checked, diags);
    styling_a11y::check_o703_magic_styling(project, diags);
    styling_a11y::check_o706_a11y_contracts(project, diags);
    state_hygiene::check_o704_pure_views(project, checked, diags);
    state_hygiene::check_o705_exhaustive_states(project, checked, diags);
    state_hygiene::check_o707_protocol_c02_hygiene(project, diags);

    if project.mode == BuildMode::Audit {
        if let Some(fe) = project
            .coc_manifest
            .as_ref()
            .and_then(|m| m.frontend.as_ref())
        {
            let out_dir = project.root_dir.join(&fe.out_dir);
            if out_dir.is_dir() {
                diags.extend(antidrift::verify_out_dir_antidrift(&out_dir));
            }
        }
    }
}
