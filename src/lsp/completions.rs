// SPDX-License-Identifier: Apache-2.0

pub fn v2_completions() -> Vec<&'static str> {
    vec![
        // Stdlib modules & official SOTA packages
        "fs", "db", "http", "ws", "pg", "redis", "crypto", "auth", "json", "toml",
        "csv", "regex", "time", "uuid", "log", "sys", "deming", "io", "argon", "ai",
        "ui", "simd", "cli", "async", "plugin", "ockham",
        "helo_math", "helo_kernels", "helo_patterns", "helo_physics", "helo_compute", "helo_agent",
        // Float math intrinsics
        "sin", "cos", "tan", "exp", "ln", "floor", "ceil", "round", "powf", "atan2", "clamp",
        // Compact scalar & core types
        "i8", "u8", "i32", "u32", "i64", "f32", "f64", "bool", "str",
        // Container, linear & sovereign types
        "Vec", "Map", "Set", "Option", "Result", "Bytes", "Json", "Db", "QueryRows",
        "Secret", "AiModel", "Server", "Request", "HttpResponse", "Channel", "Task",
        "Tensor", "Tape", "PdcaTrainer", "MmapRegion", "ShmRegion", "Plugin",
        // Keywords, hexagonal & contracts
        "fn", "pub", "struct", "enum", "impl", "port", "service", "inject", "mock",
        "extern", "mod", "use", "let", "mut", "match", "while", "loop", "return",
        "requires", "ensures", "spawn", "self", "Self",
        // Attributes & UI framework
        "#[capabilities(pure)]", "#[test]", "#[pure]", "#[export]", "#[kernel]",
        "#[repr(C)]", "#[derive(Copy, Json)]",
        "helo_ui", "VNode", "StyleSpec", "A11yProps", "AsyncState",
        "ColorToken", "SpaceToken", "RadiusToken", "ShadowToken",
        "#[component(organism)]", "#[state_machine]", "#[effect_port]",
        "#[extern_component(pkg = \"...\", symbol = \"...\")]",
        "#[circuit_breaker(max_retries = 3, backoff_ms = 250, timeout_ms = 5000)]",
    ]
}

pub fn builtin_hover_doc(word: &str) -> Option<&'static str> {
    Some(match word {
        "helo_ui" => "Official Helonium UI package (`tokens`, `node`, `state`). Run `helo ui guide --json` & `helo ui catalog --json` before authoring UI.",
        "VNode" => "Typed Helonium UI virtual node returned by `#[component]` views and lowered to `UiModuleIr`.",
        "StyleSpec" => "Closed Design-System token specification (`StyleSpec::plain()`, `StyleSpec::card_surface()`). Raw CSS values trigger `O703`.",
        "A11yProps" => "Mandatory accessibility contract (`label`, `image`, `dialog`) enforced by Oracle `O706`.",
        "AsyncState" => "Exhaustive UI async state enum (`Idle`, `Loading`, `Empty`, `Ready(T)`, `Failed(E)`) checked by `O705`.",
        "i8" => "Signed 8-bit integer scalar (native compact type).",
        "u8" => "Unsigned 8-bit byte scalar (native compact type).",
        "i32" => "Signed 32-bit integer scalar (native compact type).",
        "u32" => "Unsigned 32-bit integer scalar (native compact type).",
        "i64" => "Default signed 64-bit integer scalar.",
        "f32" => "32-bit IEEE 754 floating-point scalar.",
        "f64" => "64-bit IEEE 754 floating-point scalar.",
        "Bytes" => "Contiguous heap byte buffer supporting `.as_slice()`, `.as_mut_i32_slice()`, and zero-copy plugin ABI.",
        "Secret" => "Argon-sealed secret handle (`Secret<str>`): redacted from logs, `println`, and `#[derive(Json)]` (`O503`).",
        "MmapRegion" => "Linear read-only memory-mapped file region opened via `sys::mmap_open(path)` (`CAP_FS`).",
        "ShmRegion" => "Linear POSIX shared-memory IPC region opened via `sys::shm_region_open` (`CAP_SYS`).",
        "Plugin" => "Signed `.hplug` v2 hot-plugin capsule with deterministic fuel/memory traps and Ed25519 verification.",
        "port" => "Hexagonal architecture port interface defining method contracts (`requires` / `ensures`) woven onto adapters & mocks.",
        "service" => "Hexagonal domain service receiving injected ports via `inject` fields.",
        "inject" => "Declares a dependency-injected `&Port` or `&mut Port` slot inside a `service`.",
        "requires" => "Design-by-Contract precondition evaluated before function entry (`O402`).",
        "ensures" => "Design-by-Contract postcondition binding return value as `result` (`O402`).",
        "simd" => "Native NEON/AVX2 vectorized kernels including BitNet b1.58 `simd::ternary_matvec` and `ternary_matvec_par`.",
        "argon" => "Hardware-sealed secrets & authentication hygiene subsystem (`O501`–`O503`).",
        "ockham" => "Prompt compression and token-budget tape engine (`Ockham`).",
        "sys" => "System primitives: `sys::exec`, `sys::exec_in`, `sys::exec_stdin`, `sys::exec_status` (`CAP_SYS`), plus `mmap_open` & `shm_region_open`.",
        "cli" => "CLI primitives: `cli::arg_count`, `cli::arg`, `cli::has_flag`, `cli::flag_or`, `cli::env_or`, `cli::read_stdin` (`CAP_STDIO`), `cli::cwd` (`CAP_FS`).",
        "helo_math" => "Official pure math package: `scalar`, `vec2`, `vec3`, `vec4`, `mat4`, `quat`, `stats`.",
        "helo_kernels" => "Official BitNet b1.58 SIMD/GPU kernels & ML/SDF shaders package (`bitnet`, `ml_norm`, `ml_act`, `shaders_sdf`, `shaders_image`).",
        "helo_patterns" => "Official clean reusable patterns: `ring_buffer`, `pool`, `lru_cache`, `resilience`, `workflow`, `evaluator_loop`.",
        "helo_physics" => "Official pure physics simulation pack: `aabb`, `ray`, `integrator`, `collision`, `spatial_hash`, `particles`.",
        "helo_compute" => "Official compute pack: `dsp` (FFT/Biquad), `graph_csr`, `prob` (Bloom/CMS/HLL), `ecs`, `eval_metrics`.",
        "helo_agent" => "Official AI-agent & Harness pack: `mcp`, `schema_guard`, `workflow_gate`, `plugin_policy`, `tool_router`, `harness_lock`, `risk_gate`, `bands_monitor`.",
        _ => return None,
    })
}
