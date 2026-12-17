// SPDX-License-Identifier: Apache-2.0

use std::fs;
use std::io;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::{SystemTime, UNIX_EPOCH};

use crate::blake3::Blake3Hasher;
use crate::codegen::Target;
use crate::jit_disk_cache_auth::{disk_cache_disabled, hash_compiler_identity, load_or_create_hmac_key};
use crate::loader::{BuildMode, LoadedProject, OracleConfig, TestFilter};
use crate::project_disk_cache_codec::{decode_build, encode_build, FORMAT_VERSION};
use crate::project_disk_cache_index::{
    build_index_from_loaded, decode_index, encode_index, entry_fingerprint, read_existing_manifests,
};
use crate::span::FileRole;

pub use crate::project_disk_cache_codec::CachedProjectBuild;

pub const MAX_DISK_ENTRIES: usize = 256;
static TMP_SEQ: AtomicU64 = AtomicU64::new(0);

#[derive(Copy, Clone, Debug, PartialEq, Eq)]
pub enum CacheKind { HostedJit = 0, Executable = 1 }

#[derive(Copy, Clone, Debug)]
pub struct ProjectCacheSpec {
    pub kind: CacheKind,
    pub mode: BuildMode,
    pub target: Target,
    pub debug: bool,
    pub hosted: Option<bool>,
}

impl ProjectCacheSpec {
    pub fn hosted_jit(mode: BuildMode) -> Self {
        Self { kind: CacheKind::HostedJit, mode, target: Target::host(), debug: false, hosted: None }
    }
    pub fn binary(target: Target, debug: bool, hosted: Option<bool>) -> Self {
        Self { kind: CacheKind::Executable, mode: BuildMode::Prod, target, debug, hosted }
    }
}

pub fn cache_dir() -> PathBuf {
    if let Ok(dir) = std::env::var("HELO_PROJECT_CACHE_DIR") {
        if !dir.is_empty() { return PathBuf::from(dir); }
    }
    if let Ok(home) = std::env::var("HOME").or_else(|_| std::env::var("USERPROFILE")) {
        if !home.is_empty() { return PathBuf::from(home).join(".helonium/cache/projects"); }
    }
    std::env::temp_dir().join("helonium-project-cache")
}

pub fn key_hex(key: &[u8; 32]) -> String {
    let mut s = String::with_capacity(64);
    for b in key { use std::fmt::Write; let _ = write!(s, "{b:02x}"); }
    s
}

pub fn build_entry_path(dir: &Path, key: &[u8; 32]) -> PathBuf { dir.join(format!("{}.pbuild", key_hex(key))) }
pub fn index_entry_path(dir: &Path, key: &[u8; 32]) -> PathBuf { dir.join(format!("idx_{}.pidx", key_hex(key))) }

pub(crate) fn hash_str(h: &mut Blake3Hasher, s: &str) {
    h.update(&(s.len() as u64).to_le_bytes());
    h.update(s.as_bytes());
}

fn hash_spec(h: &mut Blake3Hasher, spec: &ProjectCacheSpec) {
    h.update(&FORMAT_VERSION.to_le_bytes());
    hash_compiler_identity(h);
    h.update(&[spec.kind as u8, u8::from(spec.debug)]);
    h.update(&[match spec.hosted { None => 0, Some(false) => 1, Some(true) => 2 }]);
    hash_str(h, spec.target.name());
    let (m_tag, f_tag) = match spec.mode {
        BuildMode::Prod => (0u8, 0u8),
        BuildMode::Test => (1, 0),
        BuildMode::Audit => (2, 0),
        BuildMode::TestFiltered(f) => (3, match f {
            TestFilter::All => 0, TestFilter::Unit => 1, TestFilter::Integ => 2, TestFilter::E2e => 3,
        }),
    };
    h.update(&[m_tag, f_tag]);
}

fn compute_key(
    spec: &ProjectCacheSpec, cfg: &OracleConfig, root_caps: u32,
    features: &[String], manifests: &[(&str, &[u8])], sources: &[(&str, &[u8])],
) -> [u8; 32] {
    let mut h = Blake3Hasher::new();
    hash_spec(&mut h, spec);
    h.update(&root_caps.to_le_bytes());
    for v in [cfg.max_file_lines, cfg.max_fn_lines, cfg.max_nesting, cfg.max_complexity, cfg.max_params] {
        h.update(&(v as u64).to_le_bytes());
    }
    h.update(&[u8::from(cfg.enforce_layers), u8::from(cfg.enforce_reachability)]);
    h.update(&(features.len() as u32).to_le_bytes());
    for f in features { hash_str(&mut h, f); }
    h.update(&(manifests.len() as u32).to_le_bytes());
    for (n, b) in manifests { hash_str(&mut h, n); h.update(&(b.len() as u64).to_le_bytes()); h.update(b); }
    h.update(&(sources.len() as u32).to_le_bytes());
    for (p, b) in sources { hash_str(&mut h, p); h.update(&(b.len() as u64).to_le_bytes()); h.update(b); }
    h.finalize()
}

pub fn lookup_key(path: &Path, spec: &ProjectCacheSpec) -> [u8; 32] {
    let canon = fs::canonicalize(path).unwrap_or_else(|_| path.to_path_buf());
    let mut h = Blake3Hasher::new();
    hash_spec(&mut h, spec);
    hash_str(&mut h, &canon.to_string_lossy());
    if let Ok(pkgs) = std::env::var("HELO_PACKAGES_DIR") { hash_str(&mut h, &pkgs); }
    h.finalize()
}

pub fn compute_project_key(project: &LoadedProject, spec: &ProjectCacheSpec) -> [u8; 32] {
    let mut features: Vec<String> = project.enabled_features.iter().cloned().collect();
    features.sort();
    let manifests = read_existing_manifests(&project.root_dir);
    let m_refs: Vec<(&str, &[u8])> = manifests.iter().map(|(n, _, b)| (n.as_str(), b.as_slice())).collect();
    let mut srcs: Vec<(&str, &[u8])> = project.source_map.files.iter()
        .filter(|f| f.role != FileRole::Synthetic)
        .map(|f| (f.sf.name.as_str(), f.sf.src.as_bytes()))
        .collect();
    srcs.sort_by(|a, b| a.0.cmp(b.0));
    compute_key(spec, &project.oracle_cfg, project.root_capabilities, &features, &m_refs, &srcs)
}

pub fn get_by_key_in_dir(dir: &Path, key: &[u8; 32]) -> Option<CachedProjectBuild> {
    let hmac_key = load_or_create_hmac_key(dir).ok()?;
    let path = build_entry_path(dir, key);
    let raw = fs::read(&path).ok()?;
    match decode_build(&raw, &hmac_key) {
        Some(hit) => Some(hit),
        None => { let _ = fs::remove_file(&path); None }
    }
}

pub fn get_by_key(key: &[u8; 32]) -> Option<CachedProjectBuild> {
    if disk_cache_disabled() { return None; }
    get_by_key_in_dir(&cache_dir(), key)
}

pub fn get_fast(path: &Path, spec: &ProjectCacheSpec) -> Option<CachedProjectBuild> {
    if disk_cache_disabled() { return None; }
    let dir = cache_dir();
    let hmac_key = load_or_create_hmac_key(&dir).ok()?;
    let idx_path = index_entry_path(&dir, &lookup_key(path, spec));
    let raw_idx = fs::read(&idx_path).ok()?;
    let Some(idx) = decode_index(&raw_idx, &hmac_key) else { let _ = fs::remove_file(&idx_path); return None; };
    if entry_fingerprint(path, spec.mode)? != idx.entry_fp { return None; }
    let disk_manifests = read_existing_manifests(&idx.root_dir);
    if disk_manifests.len() != idx.manifest_files.len()
        || disk_manifests.iter().zip(&idx.manifest_files).any(|(a, b)| a.0 != b.0 || a.1 != b.1) {
        return None;
    }
    let mut hl_data = Vec::with_capacity(idx.hl_files.len());
    for (disp, abs_p) in &idx.hl_files { hl_data.push((disp.as_str(), fs::read(abs_p).ok()?)); }
    let m_refs: Vec<(&str, &[u8])> = disk_manifests.iter().map(|(n, _, b)| (n.as_str(), b.as_slice())).collect();
    let s_refs: Vec<(&str, &[u8])> = hl_data.iter().map(|(d, b)| (*d, b.as_slice())).collect();
    let key = compute_key(spec, &idx.oracle_cfg, idx.root_capabilities, &idx.enabled_features, &m_refs, &s_refs);
    get_by_key_in_dir(&dir, &key)
}

fn prune_if_needed(dir: &Path, incoming: &Path, ext: &str) {
    if incoming.exists() { return; }
    let Ok(rd) = fs::read_dir(dir) else { return };
    let mut entries: Vec<(SystemTime, PathBuf)> = rd.flatten().filter_map(|item| {
        let p = item.path();
        if p.extension().and_then(|e| e.to_str()) != Some(ext) { return None; }
        Some((item.metadata().and_then(|m| m.modified()).unwrap_or(UNIX_EPOCH), p))
    }).collect();
    if entries.len() < MAX_DISK_ENTRIES { return; }
    let remove_count = entries.len() + 1 - MAX_DISK_ENTRIES;
    entries.sort_by(|a, b| a.0.cmp(&b.0).then_with(|| a.1.cmp(&b.1)));
    for (_, p) in entries.into_iter().take(remove_count) { let _ = fs::remove_file(p); }
}

fn atomic_write(dir: &Path, final_path: &Path, ext: &str, data: &[u8]) -> io::Result<()> {
    fs::create_dir_all(dir)?;
    prune_if_needed(dir, final_path, ext);
    let seq = TMP_SEQ.fetch_add(1, Ordering::Relaxed);
    let tmp = dir.join(format!(".tmp.{}.{seq}.part", std::process::id()));
    if let Err(e) = fs::write(&tmp, data) { let _ = fs::remove_file(&tmp); return Err(e); }
    if let Err(e) = fs::rename(&tmp, final_path) { let _ = fs::remove_file(&tmp); return Err(e); }
    Ok(())
}

pub fn put(path: &Path, spec: &ProjectCacheSpec, project: &LoadedProject, project_key: &[u8; 32], build: &CachedProjectBuild) -> io::Result<()> {
    if disk_cache_disabled() { return Ok(()); }
    let dir = cache_dir();
    let hmac_key = load_or_create_hmac_key(&dir).map_err(io::Error::other)?;
    let enc = encode_build(build, &hmac_key).ok_or_else(|| io::Error::new(io::ErrorKind::InvalidInput, "project payload exceeds u32"))?;
    atomic_write(&dir, &build_entry_path(&dir, project_key), "pbuild", &enc)?;
    if let Some(idx) = build_index_from_loaded(path, spec.mode, project, *project_key) {
        if let Some(enc_idx) = encode_index(&idx, &hmac_key) { atomic_write(&dir, &index_entry_path(&dir, &lookup_key(path, spec)), "pidx", &enc_idx)?; }
    }
    Ok(())
}
