// SPDX-License-Identifier: Apache-2.0

use std::fs;
use std::path::{Path, PathBuf};

use crate::blake3::Blake3Hasher;
use crate::loader::{discover_roots, BuildMode, LoadedProject, OracleConfig};
use crate::project_disk_cache::hash_str;
use crate::project_disk_cache_codec::{
    frame_decode, frame_encode, put_str, put_u32, put_u64, Cursor,
};
use crate::span::FileRole;

const INDEX_MAGIC: &[u8; 8] = b"HELOPDX2";
pub(crate) const MANIFEST_NAMES: [&str; 4] =
    ["helo.toml", "codernic-manifest.json", "codernic-app.json", "codernic.lock"];

pub struct ProjectIndex {
    pub entry_fp: [u8; 32],
    pub root_dir: PathBuf,
    pub oracle_cfg: OracleConfig,
    pub root_capabilities: u32,
    pub enabled_features: Vec<String>,
    pub hl_files: Vec<(String, PathBuf)>,
    pub manifest_files: Vec<(String, PathBuf)>,
    pub project_key: [u8; 32],
}

pub(crate) fn entry_fingerprint(path: &Path, mode: BuildMode) -> Option<[u8; 32]> {
    let (proj_root, src_root, mut entries) = discover_roots(path, mode).ok()?;
    entries.sort();
    let mut h = Blake3Hasher::new();
    hash_str(&mut h, &proj_root.to_string_lossy());
    hash_str(&mut h, &src_root.to_string_lossy());
    h.update(&(entries.len() as u32).to_le_bytes());
    for (p, m) in &entries {
        hash_str(&mut h, &p.to_string_lossy());
        hash_str(&mut h, m);
    }
    Some(h.finalize())
}

pub(crate) fn read_existing_manifests(root_dir: &Path) -> Vec<(String, PathBuf, Vec<u8>)> {
    let mut out = Vec::new();
    for name in MANIFEST_NAMES {
        let p = root_dir.join(name);
        if p.is_file() {
            if let Ok(bytes) = fs::read(&p) { out.push((name.to_string(), p, bytes)); }
        }
    }
    out.sort_by(|a, b| a.0.cmp(&b.0));
    out
}

pub(crate) fn build_index_from_loaded(
    path: &Path, mode: BuildMode, project: &LoadedProject, project_key: [u8; 32],
) -> Option<ProjectIndex> {
    let entry_fp = entry_fingerprint(path, mode)?;
    let mut enabled_features: Vec<String> = project.enabled_features.iter().cloned().collect();
    enabled_features.sort();
    let mut hl_files: Vec<(String, PathBuf)> = project.source_map.files.iter()
        .filter(|f| f.role != FileRole::Synthetic)
        .map(|f| {
            let p = Path::new(&f.sf.name);
            let abs = if p.is_absolute() { p.to_path_buf() } else { project.root_dir.join(p) };
            (f.sf.name.clone(), abs)
        }).collect();
    hl_files.sort_by(|a, b| a.0.cmp(&b.0));
    let manifest_files = read_existing_manifests(&project.root_dir)
        .into_iter().map(|(n, p, _)| (n, p)).collect();
    Some(ProjectIndex {
        entry_fp, root_dir: project.root_dir.clone(), oracle_cfg: project.oracle_cfg.clone(),
        root_capabilities: project.root_capabilities, enabled_features, hl_files, manifest_files,
        project_key,
    })
}

pub fn encode_index(idx: &ProjectIndex, key: &[u8; 32]) -> Option<Vec<u8>> {
    let mut body = Vec::with_capacity(256);
    body.extend_from_slice(&idx.entry_fp);
    put_str(&mut body, idx.root_dir.to_str()?)?;
    for v in [idx.oracle_cfg.max_file_lines, idx.oracle_cfg.max_fn_lines,
        idx.oracle_cfg.max_nesting, idx.oracle_cfg.max_complexity, idx.oracle_cfg.max_params] {
        put_u64(&mut body, v as u64);
    }
    body.push(u8::from(idx.oracle_cfg.enforce_layers));
    body.push(u8::from(idx.oracle_cfg.enforce_reachability));
    put_u32(&mut body, idx.root_capabilities);
    put_u32(&mut body, u32::try_from(idx.enabled_features.len()).ok()?);
    for feat in &idx.enabled_features { put_str(&mut body, feat)?; }
    put_u32(&mut body, u32::try_from(idx.hl_files.len()).ok()?);
    for (disp, p) in &idx.hl_files { put_str(&mut body, disp)?; put_str(&mut body, p.to_str()?)?; }
    put_u32(&mut body, u32::try_from(idx.manifest_files.len()).ok()?);
    for (name, p) in &idx.manifest_files { put_str(&mut body, name)?; put_str(&mut body, p.to_str()?)?; }
    body.extend_from_slice(&idx.project_key);
    frame_encode(INDEX_MAGIC, &body, key)
}

pub fn decode_index(raw: &[u8], key: &[u8; 32]) -> Option<ProjectIndex> {
    let mut cur = Cursor(frame_decode(INDEX_MAGIC, raw, key)?);
    let entry_fp = cur.hash32()?;
    let root_dir = PathBuf::from(cur.str()?);
    let oracle_cfg = OracleConfig {
        max_file_lines: cur.usize()?, max_fn_lines: cur.usize()?,
        max_nesting: cur.usize()?, max_complexity: cur.usize()?, max_params: cur.usize()?,
        enforce_layers: cur.u8()? != 0, enforce_reachability: cur.u8()? != 0,
    };
    let root_capabilities = cur.u32()?;
    let feat_len = cur.u32()? as usize;
    let mut enabled_features = Vec::with_capacity(feat_len.min(256));
    for _ in 0..feat_len { enabled_features.push(cur.str()?); }
    let hl_len = cur.u32()? as usize;
    let mut hl_files = Vec::with_capacity(hl_len.min(4096));
    for _ in 0..hl_len { hl_files.push((cur.str()?, PathBuf::from(cur.str()?))); }
    let mf_len = cur.u32()? as usize;
    let mut manifest_files = Vec::with_capacity(mf_len.min(16));
    for _ in 0..mf_len { manifest_files.push((cur.str()?, PathBuf::from(cur.str()?))); }
    let project_key = cur.hash32()?;
    if !cur.0.is_empty() { return None; }
    Some(ProjectIndex {
        entry_fp, root_dir, oracle_cfg, root_capabilities,
        enabled_features, hl_files, manifest_files, project_key,
    })
}
