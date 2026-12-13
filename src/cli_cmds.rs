// SPDX-License-Identifier: Apache-2.0

use std::fs;
use std::path::{Path, PathBuf};
use std::process::ExitCode;

use helonium::loader::BuildMode;
use helonium::{check_project, loader, sdk};

pub fn cmd_init(args: &[String]) -> ExitCode {
    let mut is_app = true;
    let mut dir: Option<&str> = None;
    for arg in args {
        if arg == "--lib" { is_app = false; }
        else if arg == "--app" { is_app = true; }
        else if !arg.starts_with('-') && dir.is_none() { dir = Some(arg); }
    }
    let Some(target_dir) = dir else {
        eprintln!("error: `helo init` requires a directory path");
        return ExitCode::from(1);
    };
    let root = Path::new(target_dir);
    let _ = fs::create_dir_all(root);
    let name = root.file_name().and_then(|s| s.to_str()).unwrap_or("app");
    if let Err(e) = helonium::coc::scaffold_coc_manifests(root, name, is_app, &["ockham"]) {
        eprintln!("error scaffolding manifest: {}", e);
        return ExitCode::from(1);
    }
    scaffold_clean_arch_files(root);
    println!("\x1b[32;1mInitialized\x1b[0m Helonium project `{}` in {}", name, target_dir);
    ExitCode::SUCCESS
}

fn scaffold_clean_arch_files(root: &Path) {
    let p = |sub: &str| root.join(sub);
    let _ = fs::create_dir_all(p("src/ports"));
    let _ = fs::create_dir_all(p("src/domain"));
    let _ = fs::create_dir_all(p("src/adapters"));
    let _ = fs::create_dir_all(p("mocks"));
    let _ = fs::create_dir_all(p("tests/unit"));
    let _ = fs::create_dir_all(p("tests/e2e"));

    let _ = fs::write(p("src/ports/notifier.hl"), "pub port NotifierPort {\n    fn notify(&mut self, msg: str) -> bool requires msg.len() > 0;\n}\n");
    let _ = fs::write(p("src/domain/onboarding.hl"), "use ports::notifier::NotifierPort;\n\n#[pure]\npub fn format_welcome(name: str) -> str requires name.len() > 0 {\n    \"Welcome, \" + name\n}\n\npub service OnboardingService {\n    inject notifier: &mut NotifierPort,\n}\n\nimpl OnboardingService {\n    pub fn welcome(&mut self, name: str) -> bool {\n        self.notifier.notify(format_welcome(name))\n    }\n}\n");
    let _ = fs::write(p("src/adapters/console_notifier.hl"), "use ports::notifier::NotifierPort;\n\npub struct ConsoleNotifier {\n    pub sent: i64,\n}\n\nimpl NotifierPort for ConsoleNotifier {\n    pub fn notify(&mut self, msg: str) -> bool {\n        println(msg);\n        self.sent += 1;\n        true\n    }\n}\n");
    let _ = fs::write(p("src/main.hl"), "use adapters::console_notifier::ConsoleNotifier;\nuse domain::onboarding::OnboardingService;\n\nfn main() {\n    let mut n = ConsoleNotifier { sent: 0 };\n    let mut svc = OnboardingService::wire(&mut n);\n    assert_eq(svc.welcome(\"Helonium\"), true);\n}\n");
    let _ = fs::write(p("mocks/notifier.mock.hl"), "use ports::notifier::NotifierPort;\n\npub mock NotifierMock for NotifierPort {\n    pub calls: i64,\n    pub last_msg: str,\n\n    pub fn notify(&mut self, msg: str) -> bool {\n        self.calls += 1;\n        self.last_msg = msg;\n        true\n    }\n}\n");
    let _ = fs::write(p("tests/unit/onboarding.unit.hl"), "use domain::onboarding::format_welcome;\nuse domain::onboarding::OnboardingService;\nuse mocks::notifier::NotifierMock;\n\n#[test]\nfn test_welcome_unit() {\n    assert_eq(format_welcome(\"Ada\"), \"Welcome, Ada\");\n    let mut mock = NotifierMock { calls: 0, last_msg: \"\" };\n    let mut svc = OnboardingService::wire(&mut mock);\n    assert_eq(svc.welcome(\"Ada\"), true);\n    assert_eq(mock.calls, 1);\n}\n");
    let _ = fs::write(p("tests/e2e/onboarding.e2e.hl"), "use adapters::console_notifier::ConsoleNotifier;\nuse domain::onboarding::OnboardingService;\n\n#[test]\nfn test_welcome_e2e() {\n    let mut n = ConsoleNotifier { sent: 0 };\n    let mut svc = OnboardingService::wire(&mut n);\n    assert_eq(svc.welcome(\"Production\"), true);\n    assert_eq(n.sent, 1);\n}\n");
}

pub fn cmd_pack(args: &[String]) -> ExitCode {
    let has_bundle_flag = args.iter().any(|a| matches!(a.as_str(), "--app" | "--caf" | "--lib" | "--cpk"));
    if !has_bundle_flag && args.iter().any(|a| a == "--plugin" || a == "--sign-key") {
        let mut fwd = vec!["--plugin".to_string()];
        fwd.extend(args.iter().cloned());
        return crate::cli_args::cmd_build(&fwd);
    }
    let mut is_app = false;
    let mut out: Option<PathBuf> = None;
    let mut target = ".";
    let mut i = 0;
    while i < args.len() {
        match args[i].as_str() {
            "--app" | "--caf" => is_app = true,
            "--lib" | "--cpk" => is_app = false,
            "-o" => { if i + 1 < args.len() { out = Some(PathBuf::from(&args[i + 1])); i += 1; } }
            s if !s.starts_with('-') => target = s,
            _ => {}
        }
        i += 1;
    }
    let path = Path::new(target);
    if let Err(e) = check_project(path) {
        eprintln!("{}", e.render(true));
        eprintln!("\x1b[31;1merror\x1b[0m: compile gate failed prior to packaging");
        return ExitCode::from(1);
    }
    let ext = if is_app { "caf" } else { "cpk" };
    let default_name = format!("{}.{}", path.file_name().and_then(|s| s.to_str()).unwrap_or("pkg"), ext);
    let out_path = out.unwrap_or_else(|| path.join(default_name));
    if let Err(e) = helonium::coc::pack_deterministic_bundle(path, &out_path, is_app) {
        eprintln!("error packing bundle: {}", e);
        return ExitCode::from(1);
    }
    let digest = fs::read(&out_path).map(|b| helonium::blake3::hash_hex(&b)).unwrap_or_default();
    println!("\x1b[32;1mPackaged\x1b[0m `{}` into {} (blake3: {})", target, out_path.display(), digest);
    ExitCode::SUCCESS
}

pub fn cmd_symbols(args: &[String]) -> ExitCode {
    let json_mode = args.iter().any(|a| a == "--json");
    let target = args.iter().find(|s| !s.starts_with('-')).map(|s| s.as_str()).unwrap_or(".");
    let path = Path::new(target);
    let project = match loader::load_project_from_path(path, BuildMode::Audit) {
        Ok(p) => p,
        Err((sm, diags)) => {
            if json_mode {
                let djson = helonium::span::diagnostics_to_json_array(Some(&sm), &diags);
                println!("{{\"ok\":false,\"diagnostics\":{djson}}}");
            } else {
                eprintln!("{}", helonium::ProjectCompileError { source_map: sm, diags }.render(true));
            }
            return ExitCode::from(1);
        }
    };
    let json = sdk::emit_symbols_json(&project.project_name, &project.ast, &project.interner, &project.source_map);
    println!("{}", json);
    ExitCode::SUCCESS
}

fn write_sdk_files(dir: &Path, name: &str, h: &str, rs: &str, ts: &str, wit: &str) {
    let _ = fs::create_dir_all(dir);
    let _ = fs::write(dir.join(format!("{}.h", name)), h);
    let _ = fs::write(dir.join(format!("{}_ffi.rs", name)), rs);
    let _ = fs::write(dir.join(format!("{}.d.ts", name)), ts);
    let _ = fs::write(dir.join(format!("{}.wit", name)), wit);
    println!("\x1b[32;1mGenerated\x1b[0m C, Rust, TypeScript, and WIT bindings in {}/", dir.display());
}

fn cmd_sdk_wit(args: &[String]) -> ExitCode {
    let (mut target, mut out) = (".", None);
    let mut i = 0;
    while i < args.len() {
        if args[i] == "-o" && i + 1 < args.len() { out = Some(PathBuf::from(&args[i + 1])); i += 1; }
        else if !args[i].starts_with('-') && args[i] != "wit" { target = &args[i]; }
        i += 1;
    }
    match sdk::generate_wit(Path::new(target)) {
        Ok(wit) => {
            if let Some(p) = out { let _ = fs::write(&p, &wit); println!("\x1b[32;1mGenerated\x1b[0m WIT bindings in {}", p.display()); }
            else { print!("{wit}"); }
            ExitCode::SUCCESS
        }
        Err(e) => { eprintln!("error generating WIT: {e}"); ExitCode::from(1) }
    }
}

pub fn cmd_sdk(args: &[String]) -> ExitCode {
    if args.iter().any(|a| a == "wit") { return cmd_sdk_wit(args); }
    if args.iter().any(|a| a == "bindgen") { return crate::cli_dx::cmd_sdk_bindgen(args); }
    let (mut target, mut out_dir) = (".", None);
    let mut i = 0;
    while i < args.len() {
        if args[i] == "-o" && i + 1 < args.len() { out_dir = Some(PathBuf::from(&args[i + 1])); i += 1; }
        else if !args[i].starts_with('-') && args[i] != "bindings" { target = &args[i]; }
        i += 1;
    }
    let path = Path::new(target);
    let project = match loader::load_project_from_path(path, BuildMode::Audit) {
        Ok(p) => p,
        Err((sm, diags)) => {
            eprintln!("{}", helonium::ProjectCompileError { source_map: sm, diags }.render(true));
            return ExitCode::from(1);
        }
    };
    let exported: Vec<usize> = project.ast.funcs.iter().enumerate().filter(|(_, f)| f.is_export).map(|(idx, _)| idx).collect();
    let (h, rs, ts) = sdk::emit_sdk_bindings(&project.project_name, &project.ast, &project.interner, &exported);
    let wit = sdk::emit_wit_from_ast(&project.project_name, &project.ast, &project.interner, &exported);
    let dir = out_dir.unwrap_or_else(|| path.join("sdk"));
    write_sdk_files(&dir, &project.project_name, &h, &rs, &ts, &wit);
    ExitCode::SUCCESS
}

pub fn cmd_oracle(args: &[String]) -> ExitCode {
    let json_mode = args.iter().any(|a| a == "--json");
    let has_comp = args.iter().any(|a| a == "--compliance" || a.starts_with("--compliance="));
    let target = args.iter().find(|s| !s.starts_with('-')).map(|s| s.as_str()).unwrap_or(".");
    match helonium::audit_project(Path::new(target)) {
        Ok((timings, report)) => {
            if json_mode || has_comp {
                println!("{}", helonium::oracle::compliance::render_oracle_cli(&report, args, json_mode));
            } else {
                print!("{}", report.render_pretty(true));
                println!("\x1b[32;1mOracle-audited\x1b[0m `{}` in {:.2}ms ({:.0} lines/s)",
                    target, timings.total.as_secs_f64() * 1000.0, timings.lines_per_sec());
            }
            ExitCode::SUCCESS
        }
        Err(e) => {
            if json_mode {
                let djson = helonium::span::diagnostics_to_json_array(Some(&e.source_map), &e.diags);
                println!("{{\"ok\":false,\"diagnostics\":{djson}}}");
            } else {
                eprintln!("{}", e.render(true));
            }
            ExitCode::from(1)
        }
    }
}


