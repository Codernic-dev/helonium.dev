// SPDX-License-Identifier: Apache-2.0

use std::fs;
use std::path::Path;

use crate::blake3::{hash_bytes, hash_hex};
use crate::codegen::{self, Target};
use crate::ir::IrModule;
use crate::lib_project::check_project_mode;
use crate::loader::BuildMode;

pub const MAGIC_HCAF_V2: &[u8; 6] = b"HCAF\x02\0";
pub const HCAF_V2_HEADER_LEN: usize = 144;
pub const CAF_KIND_INDEX: u8 = 0;
pub const CAF_KIND_NATIVE: u8 = 1;
pub const CAF_KIND_WASM: u8 = 2;
pub const CAF_KIND_WEB_LOADER: u8 = 3;
pub const CAF_KIND_GPU: u8 = 4;

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct CafEntry {
    pub path: String,
    pub target_tag: String,
    pub kind: u8,
    pub blake3: [u8; 32],
    pub bytes: Vec<u8>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct UniversalCafReport {
    pub blake3_hex: String,
    pub entry_count: usize,
    pub targets: Vec<String>,
    pub skipped_targets: Vec<String>,
}

pub(crate) fn build_caf_signing_msg(manifest_b3: &[u8; 32], entries: &[CafEntry]) -> Vec<u8> {
    let mut m = Vec::with_capacity(64 + entries.len() * 64);
    m.extend_from_slice(MAGIC_HCAF_V2);
    m.extend_from_slice(manifest_b3);
    m.extend_from_slice(&(entries.len() as u32).to_le_bytes());
    for e in entries {
        m.extend_from_slice(e.path.as_bytes());
        m.extend_from_slice(e.target_tag.as_bytes());
        m.push(e.kind);
        m.extend_from_slice(&(e.bytes.len() as u64).to_le_bytes());
        m.extend_from_slice(&e.blake3);
    }
    m
}

pub fn encode_universal_caf_v2(
    manifest_b3: &[u8; 32], entries: &[CafEntry], sign_seed: Option<&[u8; 32]>,
) -> Vec<u8> {
    let msg = build_caf_signing_msg(manifest_b3, entries);
    let (signed_flag, pubkey, sig) = if let Some(seed) = sign_seed {
        let (pk, _) = crate::rt::crypto::ed25519::keypair_from_seed(seed);
        (1u8, pk, crate::rt::crypto::ed25519::sign(seed, &msg))
    } else {
        let dig = hash_bytes(&msg);
        let mut s = [0u8; 64];
        s[0..32].copy_from_slice(&dig);
        (0u8, [0u8; 32], s)
    };
    let mut out = Vec::with_capacity(HCAF_V2_HEADER_LEN + entries.len() * 128);
    out.extend_from_slice(MAGIC_HCAF_V2);
    out.extend_from_slice(&0u16.to_le_bytes());
    out.extend_from_slice(manifest_b3);
    out.extend_from_slice(&[signed_flag, 0, 0, 0]);
    out.extend_from_slice(&pubkey);
    out.extend_from_slice(&sig);
    out.extend_from_slice(&(entries.len() as u32).to_le_bytes());
    for e in entries {
        let (pb, tb) = (e.path.as_bytes(), e.target_tag.as_bytes());
        out.extend_from_slice(&(pb.len() as u16).to_le_bytes());
        out.extend_from_slice(pb);
        out.extend_from_slice(&(tb.len() as u16).to_le_bytes());
        out.extend_from_slice(tb);
        out.push(e.kind);
        out.extend_from_slice(&(e.bytes.len() as u64).to_le_bytes());
        out.extend_from_slice(&e.blake3);
        out.extend_from_slice(&e.bytes);
    }
    out
}

fn push_entry(entries: &mut Vec<CafEntry>, path: &str, tag: &str, kind: u8, bytes: Vec<u8>) {
    entries.push(CafEntry {
        path: path.to_string(), target_tag: tag.to_string(), kind,
        blake3: hash_bytes(&bytes), bytes,
    });
}

fn collect_cpu_entries(
    ir: &IrModule, targets: &[Target], entries: &mut Vec<CafEntry>,
    built: &mut Vec<String>, skipped: &mut Vec<String>,
) -> Result<(), String> {
    let host = Target::host();
    for &tgt in targets {
        match codegen::emit_executable_with_opts(ir, tgt, false) {
            Ok(bytes) => {
                let kind = if matches!(tgt, Target::Wasm32Wasi | Target::Wasm32Web) {
                    CAF_KIND_WASM
                } else { CAF_KIND_NATIVE };
                let path = format!("bin/{}{}", tgt.name(), tgt.default_extension());
                push_entry(entries, &path, tgt.name(), kind, bytes);
                built.push(tgt.name().to_string());
                if tgt == Target::Wasm32Web {
                    let fname = format!("{}{}", tgt.name(), tgt.default_extension());
                    let mjs = codegen::wasm32::generate_web_mjs_loader(&fname);
                    push_entry(entries, "web/wasm32-web.mjs", "wasm32-web", CAF_KIND_WEB_LOADER, mjs.into_bytes());
                }
            }
            Err(e) => if tgt == host { return Err(e); } else { skipped.push(tgt.name().to_string()); }
        }
    }
    Ok(())
}

fn collect_gpu_entries(ir: &IrModule, entries: &mut Vec<CafEntry>, built: &mut Vec<String>) {
    let gpus = [
        (Target::CudaPtx, "gpu/kernels.ptx"), (Target::SpirvCompute, "gpu/kernels.spv"),
        (Target::MetalCompute, "gpu/kernels.metal"), (Target::WgslCompute, "gpu/kernels.wgsl"),
    ];
    for (tgt, path) in gpus {
        if let Ok(bytes) = codegen::emit_executable_with_opts(ir, tgt, false) {
            push_entry(entries, path, tgt.name(), CAF_KIND_GPU, bytes);
            built.push(tgt.name().to_string());
        }
    }
}

fn finalize_and_write_caf(
    project_path: &Path, project_name: &str, out_file: &Path, mut entries: Vec<CafEntry>,
    built: Vec<String>, skipped: Vec<String>, sign_seed: Option<&[u8; 32]>,
) -> Result<UniversalCafReport, String> {
    let mbytes = fs::read(project_path.join("codernic-app.json"))
        .or_else(|_| fs::read(project_path.join("codernic-manifest.json")))
        .or_else(|_| fs::read(project_path.join("helo.toml")))
        .unwrap_or_else(|_| project_name.as_bytes().to_vec());
    let manifest_b3 = hash_bytes(&mbytes);
    let idx_json = format!(
        "{{\"format\":\"hcaf-v2\",\"project\":\"{}\",\"targets\":[{}],\"skipped\":[{}]}}",
        project_name,
        built.iter().map(|s| format!("\"{s}\"")).collect::<Vec<_>>().join(","),
        skipped.iter().map(|s| format!("\"{s}\"")).collect::<Vec<_>>().join(","),
    );
    push_entry(&mut entries, "targets.json", "index", CAF_KIND_INDEX, idx_json.into_bytes());
    entries.sort_by(|a, b| a.path.cmp(&b.path));
    let bundle = encode_universal_caf_v2(&manifest_b3, &entries, sign_seed);
    if let Some(parent) = out_file.parent() { let _ = fs::create_dir_all(parent); }
    fs::write(out_file, &bundle).map_err(|e| format!("failed to write {}: {e}", out_file.display()))?;
    Ok(UniversalCafReport {
        blake3_hex: hash_hex(&bundle), entry_count: entries.len(), targets: built, skipped_targets: skipped,
    })
}

pub fn build_universal_caf(
    project_path: &Path, out_file: &Path, targets_opt: Option<&[Target]>, sign_seed: Option<&[u8; 32]>,
) -> Result<UniversalCafReport, String> {
    let (project, _, ir_mod, _) = check_project_mode(project_path, BuildMode::Prod).map_err(|e| e.render(false))?;
    let default_targets = [
        Target::LinuxX64, Target::LinuxArm64, Target::MacosUniversal,
        Target::WindowsX64, Target::Wasm32Wasi, Target::Wasm32Web,
    ];
    let targets = targets_opt.unwrap_or(&default_targets);
    let mut entries = Vec::new();
    let (mut built, mut skipped) = (Vec::new(), Vec::new());
    collect_cpu_entries(&ir_mod, targets, &mut entries, &mut built, &mut skipped)?;
    if project.ast.funcs.iter().any(|f| f.is_kernel) {
        collect_gpu_entries(&ir_mod, &mut entries, &mut built);
    }
    finalize_and_write_caf(project_path, &project.project_name, out_file, entries, built, skipped, sign_seed)
}
