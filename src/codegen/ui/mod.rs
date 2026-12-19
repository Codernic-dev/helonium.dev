// SPDX-License-Identifier: Apache-2.0

pub mod headless_layout;
pub mod headless_png;
pub mod png_font;
pub mod protocol;
pub mod react_redux;
pub mod react_ts;
pub mod react_ts_imports;
pub mod rune_emit;
pub mod synetics;
pub mod wasm_bridge;

use std::fs;
use std::path::Path;

use crate::oracle::ui::antidrift::stamp_file_content;
use crate::ui_ir::{render_emit_request_json, UiModuleIr};
pub use protocol::{EmittedFile, UiEmitterTarget};

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct UiEmitSummary {
    pub files_written: usize,
    pub rel_paths: Vec<String>,
    pub bundle_blake3: String,
}

pub fn emit_ui_to_dir(
    ir: &UiModuleIr,
    target: &UiEmitterTarget,
    out_dir: &Path,
) -> Result<UiEmitSummary, String> {
    let raw_files = collect_emitted_files(ir, target)?;
    write_stamped_files(&raw_files, out_dir)
}

pub fn collect_emitted_files(
    ir: &UiModuleIr,
    target: &UiEmitterTarget,
) -> Result<Vec<EmittedFile>, String> {
    let raw_pairs = match target {
        UiEmitterTarget::ReactTs => react_ts::emit_react_ts_files(ir),
        UiEmitterTarget::Synetics => synetics::emit_synetics_files(ir),
        UiEmitterTarget::Wasm32Web => wasm_bridge::emit_wasm32_ui_files(ir)?,
        UiEmitterTarget::Rune => rune_emit::emit_rune_files(ir),
        UiEmitterTarget::ExternalExe(exe) => {
            let req = render_emit_request_json(ir);
            return protocol::run_external_emitter(exe, &req);
        }
        UiEmitterTarget::Hplug(cap) => {
            let req = render_emit_request_json(ir);
            return protocol::run_hplug_emitter(cap, &req);
        }
    };
    let mut out = Vec::with_capacity(raw_pairs.len());
    for (rel_path, content) in raw_pairs {
        let _ = protocol::validate_rel_path(&rel_path)?;
        out.push(EmittedFile { rel_path, content });
    }
    Ok(out)
}

fn write_stamped_files(files: &[EmittedFile], out_dir: &Path) -> Result<UiEmitSummary, String> {
    fs::create_dir_all(out_dir)
        .map_err(|e| format!("cannot create output dir `{}`: {e}", out_dir.display()))?;
    let mut rel_paths = Vec::with_capacity(files.len());
    let mut digest_input = String::new();
    for f in files {
        let safe_rel = protocol::validate_rel_path(&f.rel_path)?;
        let (stamped, hex) = stamp_file_content(&safe_rel, &f.content);
        let dest = out_dir.join(&safe_rel);
        if let Some(parent) = dest.parent() {
            fs::create_dir_all(parent)
                .map_err(|e| format!("cannot create `{}`: {e}", parent.display()))?;
        }
        fs::write(&dest, stamped.as_bytes())
            .map_err(|e| format!("cannot write `{}`: {e}", dest.display()))?;
        rel_paths.push(f.rel_path.clone());
        digest_input.push_str(&f.rel_path);
        digest_input.push(':');
        digest_input.push_str(&hex);
        digest_input.push('\n');
    }
    Ok(UiEmitSummary {
        files_written: rel_paths.len(),
        rel_paths,
        bundle_blake3: crate::blake3::hash_hex(digest_input.as_bytes()),
    })
}
