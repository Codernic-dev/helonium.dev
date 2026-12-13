// SPDX-License-Identifier: Apache-2.0

use std::fmt::Write;
use crate::ui_ir::{UiEffectPortIr, UiModuleIr, UiStateMachineIr};

pub fn emit_shared_ts_files(ir: &UiModuleIr) -> Vec<(String, String)> {
    let mut files = vec![
        ("shared/async-state.types.ts".to_string(), render_async_state_types()),
        ("shared/helonium-ui-runtime.d.ts".to_string(), render_runtime_shims(ir)),
        ("tsconfig.generated.json".to_string(), render_tsconfig()),
    ];
    for sm in &ir.state_machines {
        let rel = format!("{}/{}/{}.slice.ts", sm.fsd_layer, sm.kebab_name, sm.kebab_name);
        files.push((rel, render_state_machine_slice(sm)));
    }
    for ep in &ir.effect_ports {
        let rel = format!("{}/{}/{}.saga.ts", ep.fsd_layer, ep.kebab_name, ep.kebab_name);
        files.push((rel, render_effect_port_saga(ep)));
    }
    files
}

fn render_async_state_types() -> String {
    concat!(
        "export type AsyncState<T, E> =\n",
        "  | { readonly kind: \"idle\" }\n",
        "  | { readonly kind: \"loading\" }\n",
        "  | { readonly kind: \"empty\" }\n",
        "  | { readonly kind: \"ready\"; readonly value: T }\n",
        "  | { readonly kind: \"failed\"; readonly error: E };\n",
    ).to_string()
}

fn render_tsconfig() -> String {
    concat!(
        "{\n",
        "  \"compilerOptions\": {\n",
        "    \"target\": \"ES2022\",\n",
        "    \"module\": \"ESNext\",\n",
        "    \"moduleResolution\": \"Bundler\",\n",
        "    \"jsx\": \"react-jsx\",\n",
        "    \"strict\": true,\n",
        "    \"noImplicitAny\": true,\n",
        "    \"strictNullChecks\": true,\n",
        "    \"noUnusedLocals\": true,\n",
        "    \"noUnusedParameters\": true,\n",
        "    \"exactOptionalPropertyTypes\": true,\n",
        "    \"noEmit\": true\n",
        "  },\n",
        "  \"include\": [\"./**/*.ts\", \"./**/*.tsx\", \"./**/*.d.ts\"]\n",
        "}\n"
    ).to_string()
}

fn render_runtime_shims(ir: &UiModuleIr) -> String {
    let mut s = String::new();
    s.push_str("declare namespace React {\n  type ReactNode = string | number | boolean | null | JSX.Element | readonly ReactNode[];\n  namespace JSX {\n    interface Element { readonly __heloBrand: \"react-el\"; }\n    interface IntrinsicElements { [elem: string]: Record<string, unknown>; }\n  }\n}\n");
    s.push_str("declare module \"react/jsx-runtime\" {\n  export namespace JSX {\n    interface Element { readonly __heloBrand: \"react-el\"; }\n    interface IntrinsicElements { [elem: string]: Record<string, unknown>; }\n  }\n  export const Fragment: unique symbol;\n  export function jsx(type: unknown, props: Record<string, unknown>): React.JSX.Element;\n  export function jsxs(type: unknown, props: Record<string, unknown>): React.JSX.Element;\n  export function jsxDEV(type: unknown, props: Record<string, unknown>): React.JSX.Element;\n}\n");
    let _ = writeln!(s, "declare module \"{}\" {{\n  export const tokens: Record<string, string>;\n}}", ir.registry.design_system);
    s.push_str(&super::react_ts_imports::render_pkg_shims(ir));
    s
}

fn render_state_machine_slice(sm: &UiStateMachineIr) -> String {
    let mut s = String::new();
    if sm.is_enum {
        let variants: Vec<String> = sm.items.iter().map(|i| format!("{{ readonly kind: \"{}\" }}", i.name)).collect();
        let _ = writeln!(s, "export type {} = {};", sm.name, if variants.is_empty() { "never".into() } else { variants.join(" | ") });
    } else {
        let _ = writeln!(s, "export interface {}State {{", sm.name);
        for f in &sm.items {
            let _ = writeln!(s, "  readonly {}: {};", f.name, f.ts_ty);
        }
        s.push_str("}\n");
    }
    let _ = writeln!(s, "\nexport interface {}Action {{\n  readonly type: string;\n  readonly payload?: unknown;\n}}", sm.name);
    let _ = writeln!(s, "\nexport function reduce{}(state: unknown, action: {}Action): unknown {{", sm.name, sm.name);
    let _ = writeln!(s, "  if (action.type === \"{}/reset\") {{ return action.payload ?? state; }}", sm.kebab_name);
    s.push_str("  return state;\n}\n");
    s
}

fn render_effect_port_saga(ep: &UiEffectPortIr) -> String {
    let (max_retries, backoff_ms, _timeout_ms) = ep.circuit_breaker;
    let mut s = String::new();
    let _ = writeln!(s, "export interface {}Port {{", ep.name);
    for m in &ep.methods {
        let params: Vec<String> = m.params.iter().map(|p| format!("{}: {}", p.name, p.ts_ty)).collect();
        let _ = writeln!(s, "  readonly {}: ({}) => Promise<{}>;", m.name, params.join(", "), m.ret_ts_ty);
    }
    s.push_str("}\n\nexport interface SagaCircuitBreaker {\n  readonly maxRetries: number;\n  readonly backoffMs: number;\n}\n");
    let _ = writeln!(s, "\nexport const {}_CIRCUIT_BREAKER: SagaCircuitBreaker = {{ maxRetries: {}, backoffMs: {} }};",
        ep.kebab_name.replace('-', "_").to_ascii_uppercase(), max_retries, backoff_ms);
    let _ = writeln!(s, "\nexport async function* run{}Saga(port: {}Port): AsyncGenerator<string, void, unknown> {{", ep.name, ep.name);
    s.push_str("  let failures = 0;\n  while (failures < ");
    let _ = write!(s, "{}_CIRCUIT_BREAKER.maxRetries", ep.kebab_name.replace('-', "_").to_ascii_uppercase());
    s.push_str(") {\n    try {\n      yield \"ready\";\n      void port;\n      return;\n    } catch {\n      failures += 1;\n    }\n  }\n  yield \"circuit_open\";\n}\n");
    s
}
