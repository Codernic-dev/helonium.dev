// Copyright (c) Tadeop. All rights reserved.
// Strangler-Fig Bidirectional C-ABI FFI Bridge Emitter (`rust_ffi_bridge/` + `sdk/`).

use std::fs;
use std::path::Path;

use helonium::loader::BuildMode;
use crate::model::{BridgeReport, FfiBridgeFn, MigProject};

pub fn emit_ffi_bridge_adapter_hl(ffi_fns: &[FfiBridgeFn]) -> String {
    let mut out = String::from("#[capabilities(ffi)];\n\nextern \"C\" {\n");
    for f in ffi_fns {
        let params: Vec<String> = f.params.iter().map(|(n, _, hty)| format!("{}: {}", n, hty)).collect();
        let ret = f.ret_helo_ty.as_ref().map(|r| format!(" -> {}", r)).unwrap_or_default();
        out.push_str(&format!("    fn __c_{}({}){};\n", f.name, params.join(", "), ret));
    }
    out.push_str("}\n");
    for f in ffi_fns {
        let params: Vec<String> = f.params.iter().map(|(n, _, hty)| format!("{}: {}", n, hty)).collect();
        let args: Vec<String> = f.params.iter().map(|(n, _, _)| n.clone()).collect();
        let ret = f.ret_helo_ty.as_ref().map(|r| format!(" -> {}", r)).unwrap_or_default();
        out.push_str(&format!(
            "\n#[export]\npub fn {}({}){} {{\n    __c_{}({})\n}}\n",
            f.name, params.join(", "), ret, f.name, args.join(", ")
        ));
    }
    out
}

pub fn emit_rust_ffi_crate(
    out_root: &Path,
    project_name: &str,
    ffi_fns: &[FfiBridgeFn],
) -> Result<String, String> {
    let bridge_dir = out_root.join("rust_ffi_bridge");
    let src_dir = bridge_dir.join("src");
    fs::create_dir_all(&src_dir).map_err(|e| e.to_string())?;

    let cargo_toml = format!(
        "[workspace]\n\n[package]\nname = \"{}_ffi_bridge\"\nversion = \"0.1.0\"\nedition = \"2021\"\n\n[lib]\ncrate-type = [\"cdylib\", \"staticlib\", \"rlib\"]\n",
        project_name
    );
    fs::write(bridge_dir.join("Cargo.toml"), cargo_toml).map_err(|e| e.to_string())?;

    let mut lib_rs = String::from("// Auto-generated C-ABI Strangler-Fig Bridge for Tier-C unsafe Rust routines.\n\n");
    for f in ffi_fns {
        let inner_name = format!("__rust_impl_{}", f.name);
        let renamed = f.original_rust_src.replacen(&format!("fn {}", f.name), &format!("fn {}", inner_name), 1);
        lib_rs.push_str(&renamed);
        for sym_prefix in ["__c_", ""] {
            lib_rs.push_str("\n#[no_mangle]\n");
            let params: Vec<String> = f.params.iter().map(|(n, rty, _)| format!("{}: {}", n, rty)).collect();
            let args: Vec<String> = f.params.iter().map(|(n, _, _)| format!("{} as _", n)).collect();
            let ret = f.ret_rust_ty.as_ref().map(|r| format!(" -> {}", r)).unwrap_or_default();
            lib_rs.push_str(&format!("pub extern \"C\" fn {}{}({}){} {{\n", sym_prefix, f.name, params.join(", "), ret));
            let call = format!("unsafe {{ {}({}) }}", inner_name, args.join(", "));
            if f.ret_rust_ty.is_some() {
                lib_rs.push_str(&format!("    ({}) as _\n", call));
            } else {
                lib_rs.push_str(&format!("    {};\n", call));
            }
            lib_rs.push_str("}\n");
        }
        lib_rs.push('\n');
    }
    fs::write(src_dir.join("lib.rs"), lib_rs).map_err(|e| e.to_string())?;
    Ok(bridge_dir.display().to_string())
}

pub fn emit_polyglot_sdk_for_project(
    helo_root: &Path,
    proj: &MigProject,
) -> Result<(String, Vec<String>), String> {
    let sdk_dir = helo_root.join("sdk");
    fs::create_dir_all(&sdk_dir).map_err(|e| e.to_string())?;
    let loaded = helonium::loader::load_project_from_path(helo_root, BuildMode::Audit)
        .map_err(|(sm, diags)| helonium::ProjectCompileError { source_map: sm, diags }.render(false))?;
    let exported: Vec<usize> = loaded.ast.funcs.iter().enumerate()
        .filter(|(_, f)| f.is_export)
        .map(|(i, _)| i)
        .collect();
    let exported_names: Vec<String> = exported.iter()
        .map(|&i| loaded.interner.resolve(loaded.ast.funcs[i].name).to_string())
        .collect();
    let (h, rs, ts) = helonium::sdk::emit_sdk_bindings(&proj.name, &loaded.ast, &loaded.interner, &exported);
    fs::write(sdk_dir.join(format!("{}.h", proj.name)), h).map_err(|e| e.to_string())?;
    fs::write(sdk_dir.join(format!("{}_ffi.rs", proj.name)), rs).map_err(|e| e.to_string())?;
    fs::write(sdk_dir.join(format!("{}.d.ts", proj.name)), ts).map_err(|e| e.to_string())?;
    Ok((sdk_dir.display().to_string(), exported_names))
}

pub fn build_bridge_report(
    proj: &MigProject,
    out_root: &Path,
    rust_ffi_dir: String,
    sdk_dir: String,
    exported_helo_fns: Vec<String>,
) -> BridgeReport {
    BridgeReport {
        project_name: proj.name.clone(),
        output_dir: out_root.display().to_string(),
        rust_ffi_crate_dir: rust_ffi_dir,
        sdk_dir,
        bridged_rust_fns: proj.ffi_fns.iter().map(|f| f.name.clone()).collect(),
        exported_helo_fns,
    }
}
