// SPDX-License-Identifier: Apache-2.0

use std::sync::{Arc, Mutex, OnceLock};

use crate::codegen::jit::MappedJitModule;

use super::plugin_sandbox::{self, SandboxGuard};

pub const DEFAULT_MAX_TICKS: i64 = 10_000_000;
pub const DEFAULT_MAX_BYTES: i64 = 64 * 1024 * 1024;

pub fn get_plugin_args() -> (String, i64, i64) {
    plugin_sandbox::get_args()
}

pub fn set_plugin_ret(val: i64) {
    plugin_sandbox::set_ret_i64(val);
}

pub type JitCompileFn = fn(&str, &[u8; 32], u32) -> Result<(u32, Vec<u8>), String>;
static JIT_COMPILER: OnceLock<JitCompileFn> = OnceLock::new();

pub fn register_jit_plugin_compiler(cb: JitCompileFn) {
    let _ = JIT_COMPILER.set(cb);
}

#[derive(Clone)]
pub enum PluginBackend {
    NativeJit(Arc<MappedJitModule>),
    WasmVm(Vec<u8>),
}

#[derive(Clone)]
pub struct PluginEntry {
    pub abi_hash: [u8; 32],
    pub cap_mask: u32,
    pub backend: PluginBackend,
    pub blob: Vec<u8>,
    pub blob_hash_hex: String,
    pub gpu_slices: Vec<(u8, Vec<u8>)>,
}

static PLUGINS: OnceLock<Mutex<Vec<Option<PluginEntry>>>> = OnceLock::new();

fn plugins() -> &'static Mutex<Vec<Option<PluginEntry>>> {
    PLUGINS.get_or_init(|| Mutex::new(vec![None]))
}

fn parse_hex32(hex: &str) -> Option<[u8; 32]> {
    if hex.len() != 64 {
        return None;
    }
    let mut out = [0u8; 32];
    for i in 0..32 {
        out[i] = u8::from_str_radix(&hex[i * 2..i * 2 + 2], 16).ok()?;
    }
    Some(out)
}

type LoadedCap = (u32, PluginBackend, Vec<u8>, String, Vec<(u8, Vec<u8>)>);

fn load_hplug_v3_data(bytes: &[u8], abi_hash: &[u8; 32], max_caps: u32) -> Result<LoadedCap, String> {
    use crate::rt::plugin_capsule_v3::{
        decode_v3_with_env_trust, select_slice_for_host, ARCH_WASM32, PAYLOAD_GPU_METAL,
        PAYLOAD_GPU_PTX, PAYLOAD_GPU_SPIRV, PAYLOAD_GPU_WGSL,
    };
    let cap = decode_v3_with_env_trust(bytes, Some(abi_hash))?;
    if (cap.cap_mask & !max_caps) != 0 {
        return Err(format!("capsule exceeds max capabilities: {:#x} vs {:#x}", cap.cap_mask, max_caps));
    }
    let sel = select_slice_for_host(&cap).ok_or("no compatible native or wasm32 slice in v3 capsule")?;
    let hash_hex = crate::blake3::hash_hex(&sel.bytes);
    let backend = if sel.kind == ARCH_WASM32 {
        PluginBackend::WasmVm(sel.bytes.clone())
    } else {
        PluginBackend::NativeJit(Arc::new(MappedJitModule::map_verified_blob(&sel.bytes)?))
    };
    let gpu_slices = cap.slices.into_iter()
        .filter(|s| matches!(s.kind, PAYLOAD_GPU_PTX | PAYLOAD_GPU_SPIRV | PAYLOAD_GPU_METAL | PAYLOAD_GPU_WGSL))
        .map(|s| (s.kind, s.bytes)).collect();
    Ok((cap.cap_mask, backend, sel.bytes, hash_hex, gpu_slices))
}

fn load_capsule_or_source(path: &str, abi_hash: &[u8; 32], max_caps: u32) -> Result<LoadedCap, String> {
    if path.ends_with(".hplug") {
        let bytes = std::fs::read(path).map_err(|e| format!("cannot read {path}: {e}"))?;
        if bytes.starts_with(crate::rt::plugin_capsule_v3::HPLUG_MAGIC_V3) {
            return load_hplug_v3_data(&bytes, abi_hash, max_caps);
        }
        let cap = crate::rt::plugin_capsule::decode_and_verify_hplug(&bytes, Some(abi_hash))?;
        if (cap.cap_mask & !max_caps) != 0 {
            return Err(format!("capsule exceeds max capabilities: {:#x} vs {:#x}", cap.cap_mask, max_caps));
        }
        let hash_hex = crate::blake3::hash_hex(&cap.blob);
        let mapped = Arc::new(MappedJitModule::map_verified_blob(&cap.blob)?);
        return Ok((cap.cap_mask, PluginBackend::NativeJit(mapped), cap.blob, hash_hex, Vec::new()));
    }
    if path.ends_with(".hl") {
        let compiler = JIT_COMPILER.get().ok_or("no JIT compiler registered for .hl plugins")?;
        let source = std::fs::read_to_string(path).map_err(|e| format!("cannot read {path}: {e}"))?;
        let (eff_caps, blob) = compiler(&source, abi_hash, max_caps)?;
        let hash_hex = crate::blake3::hash_hex(&blob);
        let mapped = Arc::new(MappedJitModule::map_verified_blob(&blob)?);
        return Ok((eff_caps, PluginBackend::NativeJit(mapped), blob, hash_hex, Vec::new()));
    }
    Err(format!("unsupported plugin file format: {path}"))
}

pub fn load_plugin(path: &str, expected_abi_hex: &str, max_caps: u32) -> Result<u64, String> {
    let abi_hash = parse_hex32(expected_abi_hex).ok_or("invalid expected ABI hash hex")?;
    let (cap_mask, backend, blob, hash_hex, gpu_slices) = load_capsule_or_source(path, &abi_hash, max_caps)?;
    crate::rt::receipt::record_plugin_hash(hash_hex.clone());
    let mut g = plugins().lock().unwrap_or_else(|e| e.into_inner());
    let handle = g.len() as u64;
    g.push(Some(PluginEntry { abi_hash, cap_mask, backend, blob, blob_hash_hex: hash_hex, gpu_slices }));
    Ok(handle)
}

pub fn reload_plugin(handle: u64, new_path: &str) -> bool {
    let Some((abi_hash, max_caps)) = ({
        let g = plugins().lock().unwrap_or_else(|e| e.into_inner());
        g.get(handle as usize).and_then(|x| x.as_ref()).map(|e| (e.abi_hash, e.cap_mask))
    }) else { return false; };
    let Ok((cap_mask, backend, blob, hash_hex, gpu_slices)) = load_capsule_or_source(new_path, &abi_hash, max_caps) else {
        return false;
    };
    crate::rt::receipt::record_plugin_hash(hash_hex.clone());
    let mut g = plugins().lock().unwrap_or_else(|e| e.into_inner());
    if let Some(Some(entry)) = g.get_mut(handle as usize) {
        if entry.abi_hash == abi_hash {
            entry.cap_mask = cap_mask;
            entry.backend = backend;
            entry.blob = blob;
            entry.blob_hash_hex = hash_hex;
            entry.gpu_slices = gpu_slices;
            return true;
        }
    }
    false
}

pub fn get_plugin_blob(handle: u64) -> Option<(Vec<u8>, u32)> {
    let g = plugins().lock().unwrap_or_else(|e| e.into_inner());
    g.get(handle as usize).and_then(|x| x.as_ref()).and_then(|e| match &e.backend {
        PluginBackend::NativeJit(_) => Some((e.blob.clone(), e.cap_mask)),
        PluginBackend::WasmVm(_) => None,
    })
}

pub fn get_plugin_entry(handle: u64) -> Option<(Arc<MappedJitModule>, u32)> {
    let g = plugins().lock().unwrap_or_else(|e| e.into_inner());
    g.get(handle as usize).and_then(|x| x.as_ref()).and_then(|e| match &e.backend {
        PluginBackend::NativeJit(m) => Some((Arc::clone(m), e.cap_mask)),
        PluginBackend::WasmVm(_) => None,
    })
}

pub fn get_plugin_gpu_slice(handle: u64, gpu_kind: u8) -> Option<Vec<u8>> {
    let g = plugins().lock().unwrap_or_else(|e| e.into_inner());
    g.get(handle as usize)
        .and_then(|x| x.as_ref())
        .and_then(|e| e.gpu_slices.iter().find(|(k, _)| *k == gpu_kind).map(|(_, b)| b.clone()))
}

pub fn call_plugin_i64(handle: u64, method_name: &str, a0: i64, a1: i64) -> i64 {
    let backend_opt = {
        let g = plugins().lock().unwrap_or_else(|e| e.into_inner());
        g.get(handle as usize).and_then(|x| x.as_ref()).map(|e| (e.backend.clone(), e.cap_mask))
    };
    let Some((backend, cap_mask)) = backend_opt else { return -1; };
    match backend {
        PluginBackend::NativeJit(mapped) => {
            let guard = SandboxGuard::enter(cap_mask, DEFAULT_MAX_TICKS, DEFAULT_MAX_BYTES as usize, method_name.to_string(), a0, a1, 0);
            let res = mapped.execute();
            let outcome = guard.finish();
            if outcome.trapped.is_some() { -1 } else { outcome.ret_i64.unwrap_or(res as i64) }
        }
        PluginBackend::WasmVm(wasm) => {
            crate::rt::plugin_capsule_v3::exec_wasm_plugin_i64(&wasm, method_name, a0, a1)
        }
    }
}
