// SPDX-License-Identifier: Apache-2.0

use std::collections::HashMap;
use std::sync::{OnceLock, RwLock};
use std::time::Instant;
use crate::codegen::{self, Target};
use crate::loader::{self, BuildMode, OracleConfig};
use crate::span::{Diagnostic, FileRole, Span};
use crate::{check_source, check_source_with_opts, dce, ir, oracle, rt, sema, CompileTimings};

type JitPluginCacheMap = HashMap<([u8; 32], u32), (u32, Vec<u8>)>;
static JIT_PLUGIN_CACHE: OnceLock<RwLock<JitPluginCacheMap>> = OnceLock::new();
const JIT_PLUGIN_CACHE_MAX: usize = 512;

fn jit_plugin_cache() -> &'static RwLock<JitPluginCacheMap> {
    JIT_PLUGIN_CACHE.get_or_init(|| RwLock::new(HashMap::new()))
}

fn compile_hl_plugin_uncached(src: &str, max_caps: u32) -> Result<(u32, Vec<u8>), String> {
    let mut project = loader::load_single_source_with_features(
        "<plugin>", src, FileRole::Prod, OracleConfig::default(), BuildMode::Prod,
        std::collections::HashSet::new(), max_caps,
    ).map_err(|diags| format!("plugin parse failed: {:?}", diags))?;
    sema::weave_port_contracts(&mut project.ast);
    sema::monomorphize_generics(&mut project.ast, &mut project.interner);
    let checked = sema::check_program_with_features(
        &project.ast, &project.mod_by_path, &project.interner, &project.enabled_features,
    ).map_err(|diags| format!("plugin sema failed: {:?}", diags))?;
    oracle::run_oracles(&project, &checked).map_err(|diags| format!("plugin oracles failed: {:?}", diags))?;
    let eff_caps = project.source_map.files.first().map_or(max_caps, |f| f.cap_mask & max_caps);
    let mut ir_mod = ir::lower_program(&project.ast, &checked, &project.interner);
    let _ = dce::shake_ir_module(&mut ir_mod, &[]);
    ir::opt::optimize_module(&mut ir_mod);
    ir::fuel_pass::instrument_module_fuel(&mut ir_mod);
    let blob = codegen::jit::emit_hosted_blob(&ir_mod, Target::host()).map_err(|e| format!("plugin codegen failed: {}", e))?;
    Ok((eff_caps, blob))
}

fn insert_mem_cache(key: ([u8; 32], u32), val: &(u32, Vec<u8>)) {
    let mut cache = jit_plugin_cache().write().unwrap_or_else(|e| e.into_inner());
    if cache.len() >= JIT_PLUGIN_CACHE_MAX {
        cache.clear();
    }
    cache.insert(key, val.clone());
}

pub fn clear_jit_plugin_memory_cache() {
    jit_plugin_cache().write().unwrap_or_else(|e| e.into_inner()).clear();
}

pub fn jit_compile_hl_plugin(src: &str, _abi_hash: &[u8; 32], max_caps: u32) -> Result<(u32, Vec<u8>), String> {
    let key = (crate::blake3::hash_bytes(src.as_bytes()), max_caps);
    if let Some(hit) = jit_plugin_cache().read().unwrap_or_else(|e| e.into_inner()).get(&key) {
        return Ok(hit.clone());
    }
    if let Some(disk_hit) = crate::jit_disk_cache::get(src.as_bytes(), max_caps) {
        let align = codegen::jit::JIT_GUARD_PAGE.max(codegen::jit::pages::host_page_size());
        if codegen::jit::ffi::validate_blob_header(&disk_hit.1, align).is_ok() {
            insert_mem_cache(key, &disk_hit);
            return Ok(disk_hit);
        }
    }
    let compiled = compile_hl_plugin_uncached(src, max_caps)?;
    let _ = crate::jit_disk_cache::put(src.as_bytes(), max_caps, compiled.0, &compiled.1);
    insert_mem_cache(key, &compiled);
    Ok(compiled)
}

pub fn ensure_jit_plugin_compiler() {
    static ONCE: std::sync::Once = std::sync::Once::new();
    ONCE.call_once(|| {
        rt::plugin_rt::register_jit_plugin_compiler(jit_compile_hl_plugin);
    });
}

pub fn compile_verified_hosted_jit(src: &str) -> Result<(CompileTimings, codegen::jit::VerifiedJitBlob), Vec<Diagnostic>> {
    let total_start = Instant::now();
    let (mut timings, ir_mod) = check_source(src)?;
    let t4 = Instant::now();
    let blob = codegen::jit::emit_verified_hosted_blob_from_ir(&ir_mod, Target::host())
        .map_err(|msg| vec![Diagnostic::error("E0601", Span::new(0, 0), msg)])?;
    timings.codegen = t4.elapsed();
    timings.total = total_start.elapsed();
    Ok((timings, blob))
}

pub fn compile_hosted_jit(src: &str) -> Result<(CompileTimings, Vec<u8>), Vec<Diagnostic>> {
    let total_start = Instant::now();
    let (mut timings, ir_mod) = check_source(src)?;
    let t4 = Instant::now();
    let blob = codegen::jit::emit_hosted_blob(&ir_mod, Target::host())
        .map_err(|msg| vec![Diagnostic::error("E0601", Span::new(0, 0), msg)])?;
    timings.codegen = t4.elapsed();
    timings.total = total_start.elapsed();
    Ok((timings, blob))
}

pub fn run_source_jit_with_opts(
    src: &str,
    features: &[&str],
    cap_mask: u32,
    program_args: Vec<String>,
) -> Result<(CompileTimings, i32), Vec<Diagnostic>> {
    ensure_jit_plugin_compiler();
    let total_start = Instant::now();
    let (mut timings, ir_mod) = check_source_with_opts(src, features, cap_mask)?;
    let t4 = Instant::now();
    let blob = codegen::jit::emit_verified_hosted_blob_from_ir(&ir_mod, Target::host())
        .map_err(|msg| vec![Diagnostic::error("E0601", Span::new(0, 0), msg)])?;
    timings.codegen = t4.elapsed();
    timings.total = total_start.elapsed();
    rt::set_program_args(program_args);
    let code = codegen::jit::execute_verified_hosted_module(&blob)
        .map_err(|msg| vec![Diagnostic::error("E0602", Span::new(0, 0), msg)])?;
    Ok((timings, code))
}

pub fn run_source_jit(src: &str, program_args: Vec<String>) -> Result<(CompileTimings, i32), Vec<Diagnostic>> {
    run_source_jit_with_opts(src, &[], crate::coc::CAP_ALL, program_args)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn jit_plugin_cache_hits_and_isolates_caps() {
        let src = "#[capabilities(pure)]\nfn main() -> i64 { 40 + 2 }\n";
        let abi = [0u8; 32];
        let t0 = Instant::now();
        let first = jit_compile_hl_plugin(src, &abi, crate::coc::CAP_ALL).expect("cold compile");
        let cold_ns = t0.elapsed().as_nanos();
        let t1 = Instant::now();
        let second = jit_compile_hl_plugin(src, &abi, crate::coc::CAP_ALL).expect("warm hit");
        let warm_ns = t1.elapsed().as_nanos();
        assert_eq!(first, second);
        let diff_caps = jit_compile_hl_plugin(src, &abi, 0).expect("cap key isolation");
        assert!(!diff_caps.1.is_empty());
        assert!(warm_ns <= cold_ns, "expected warm cache hit ({warm_ns}ns) <= cold ({cold_ns}ns)");
        let handles: Vec<_> = (0..4).map(|_| {
            std::thread::spawn(|| jit_compile_hl_plugin(src, &[0u8; 32], crate::coc::CAP_ALL).unwrap())
        }).collect();
        for h in handles {
            assert_eq!(h.join().unwrap(), first);
        }
    }
}
