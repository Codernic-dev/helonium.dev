// SPDX-License-Identifier: Apache-2.0

use std::fs;
use std::io::Write;
use std::path::{Component, Path, PathBuf};
use std::process::{Command, Stdio};

use crate::coc::manifest_json::{get_array, get_str};
use crate::codegen::jit::MappedJitModule;
use crate::rt::bytes_store::{alloc_bytes_buf, read_bytes_buf};
use crate::rt::json::{parse_json_str, JsonVal};
use crate::rt::plugin_rt::{DEFAULT_MAX_BYTES, DEFAULT_MAX_TICKS};
use crate::rt::plugin_sandbox::SandboxGuard;

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum UiEmitterTarget {
    ReactTs,
    Synetics,
    Wasm32Web,
    Rune,
    ExternalExe(PathBuf),
    Hplug(PathBuf),
}

impl UiEmitterTarget {
    pub fn parse(target: &str, emitter_opt: Option<&str>) -> Result<Self, String> {
        if let Some(em) = emitter_opt.filter(|s| !s.is_empty()) {
            let p = PathBuf::from(em);
            return Ok(if p.extension().is_some_and(|e| e == "hplug") {
                Self::Hplug(p)
            } else {
                Self::ExternalExe(p)
            });
        }
        match target {
            "react-ts" | "react" => Ok(Self::ReactTs),
            "synetics" | "syn" => Ok(Self::Synetics),
            "wasm32-web" | "wasm" => Ok(Self::Wasm32Web),
            "rune" | "rune-gpu" => Ok(Self::Rune),
            other => Err(format!("unknown UI target `{other}` (use react-ts, synetics, wasm32-web, rune, or --emitter)")),
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct EmittedFile {
    pub rel_path: String,
    pub content: String,
}

pub fn validate_rel_path(rel: &str) -> Result<PathBuf, String> {
    if rel.is_empty() || rel.contains('\\') {
        return Err(format!("invalid emitter relative path `{rel}`"));
    }
    let p = Path::new(rel);
    if p.is_absolute() {
        return Err(format!("emitter path traversal blocked (absolute path): `{rel}`"));
    }
    for comp in p.components() {
        if !matches!(comp, Component::Normal(_)) {
            return Err(format!("emitter path traversal blocked: `{rel}`"));
        }
    }
    Ok(p.to_path_buf())
}

pub fn run_external_emitter(exe: &Path, request_json: &str) -> Result<Vec<EmittedFile>, String> {
    let mut child = Command::new(exe)
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .map_err(|e| format!("failed to launch emitter `{}`: {e}", exe.display()))?;
    if let Some(mut stdin) = child.stdin.take() {
        stdin
            .write_all(request_json.as_bytes())
            .map_err(|e| format!("failed writing UiModuleIr to emitter stdin: {e}"))?;
    }
    let out = child
        .wait_with_output()
        .map_err(|e| format!("emitter `{}` wait failed: {e}", exe.display()))?;
    if !out.status.success() {
        let err = String::from_utf8_lossy(&out.stderr);
        return Err(format!("emitter `{}` failed ({}): {}", exe.display(), out.status, err.trim()));
    }
    let stdout = String::from_utf8(out.stdout)
        .map_err(|e| format!("emitter `{}` produced non-UTF8 JSON: {e}", exe.display()))?;
    parse_emitter_response_json(&stdout)
}

pub fn run_hplug_emitter(hplug_path: &Path, request_json: &str) -> Result<Vec<EmittedFile>, String> {
    let bytes = fs::read(hplug_path)
        .map_err(|e| format!("cannot read emitter capsule `{}`: {e}", hplug_path.display()))?;
    let (cap_mask, blob) = if bytes.starts_with(crate::rt::plugin_capsule_v3::HPLUG_MAGIC_V3) {
        let cap = crate::rt::plugin_capsule_v3::decode_v3_with_env_trust(&bytes, None)?;
        let sel = crate::rt::plugin_capsule_v3::select_slice_for_host(&cap)
            .ok_or_else(|| "no compatible host slice in v3 emitter capsule".to_string())?;
        if sel.kind == crate::rt::plugin_capsule_v3::ARCH_WASM32 {
            return Err("v3 emitter capsule has no native JIT slice for host".to_string());
        }
        (cap.cap_mask, sel.bytes)
    } else {
        let cap = crate::rt::plugin_capsule::decode_and_verify_hplug(&bytes, None)?;
        (cap.cap_mask, cap.blob)
    };
    if (cap_mask & !crate::coc::CAP_UI) != 0 {
        return Err(format!("emitter capsule `{}` exceeds allowed capabilities (pure/ui only)", hplug_path.display()));
    }
    let mapped = MappedJitModule::map_verified_blob(&blob)?;
    let in_handle = alloc_bytes_buf(request_json.as_bytes().to_vec());
    let guard = SandboxGuard::enter(
        cap_mask, DEFAULT_MAX_TICKS, DEFAULT_MAX_BYTES as usize,
        "emit_ui".to_string(), 0, 0, in_handle,
    );
    let _ = mapped.execute();
    let outcome = guard.finish();
    if let Some(trap) = outcome.trapped {
        return Err(format!("emitter capsule trapped: {}", trap.message()));
    }
    let ret_h = outcome.ret_bytes_handle.ok_or("emitter capsule returned no output bytes")?;
    let ret_str = String::from_utf8(read_bytes_buf(ret_h))
        .map_err(|e| format!("emitter capsule returned non-UTF8 JSON: {e}"))?;
    parse_emitter_response_json(&ret_str)
}

pub fn parse_emitter_response_json(raw: &str) -> Result<Vec<EmittedFile>, String> {
    let val = parse_json_str(raw).ok_or_else(|| "invalid JSON response from UI emitter".to_string())?;
    if let Some(diags) = get_array(&val, "diagnostics") {
        for d in diags {
            if let JsonVal::Str(msg) = d {
                return Err(format!("emitter diagnostic error: {msg}"));
            }
            if let Some(msg) = get_str(d, "message") {
                return Err(format!("emitter diagnostic error: {msg}"));
            }
        }
    }
    let files_arr = get_array(&val, "files")
        .ok_or_else(|| "UI emitter response missing `files` array".to_string())?;
    let mut out = Vec::with_capacity(files_arr.len());
    for item in files_arr {
        let rel_path = get_str(item, "rel_path")
            .ok_or_else(|| "UI emitter file entry missing `rel_path`".to_string())?;
        let content = get_str(item, "content")
            .ok_or_else(|| format!("UI emitter file `{rel_path}` missing `content`"))?;
        let _ = validate_rel_path(&rel_path)?;
        out.push(EmittedFile { rel_path, content });
    }
    Ok(out)
}
