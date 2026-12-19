// SPDX-License-Identifier: Apache-2.0

use std::fs;
use std::path::{Path, PathBuf};
use std::process::ExitCode;

use helonium::codegen::ui::{emit_ui_to_dir, UiEmitterTarget};
use helonium::loader::BuildMode;
use helonium::oracle::ui::antidrift::verify_out_dir_antidrift;
use helonium::ui_ir::{lower_project_to_ui_ir, render_ui_ir_json};
use helonium::{check_project_mode, ProjectCompileError};

const LB: char = '\x7b';
const RB: char = '\x7d';

pub fn cmd_ui(args: &[String]) -> ExitCode {
    if args.is_empty() || matches!(args[0].as_str(), "-h" | "--help" | "help") {
        print_ui_help();
        return ExitCode::SUCCESS;
    }
    match args[0].as_str() {
        "init" => cmd_ui_init(&args[1..]),
        "catalog" => crate::cli_ui_brick::cmd_ui_catalog(&args[1..]),
        "assemble" => crate::cli_ui_brick::cmd_ui_assemble(&args[1..]),
        "guide" => crate::cli_ui_brick::cmd_ui_guide(&args[1..]),
        "sync-registry" => crate::cli_ui_sync::cmd_ui_sync_registry(&args[1..]),
        "build" => cmd_ui_build(&args[1..]),
        "verify" => cmd_ui_verify(&args[1..]),
        "ir" => cmd_ui_ir(&args[1..]),
        "dump" => crate::cli_ui_headless::cmd_ui_dump(&args[1..]),
        "snap" => crate::cli_ui_headless::cmd_ui_snap(&args[1..]),
        other => { eprintln!("unknown `helo ui` subcommand `{other}`"); print_ui_help(); ExitCode::from(1) }
    }
}

fn print_ui_help() {
    println!(concat!(
        "Helonium UI (Agentic Frontend Backbone):\n",
        "  helo ui init <dir> [--target react-ts|synetics|wasm32-web|rune] [--emitter <path>]\n",
        "  helo ui guide [path] [--json]\n",
        "  helo ui catalog [path] [--level atom|molecule|organism] [--search <q>] [--json]\n",
        "  helo ui assemble <bp.xml|json> [--project <dir>] [--write] [--build] [--json]\n",
        "  helo ui sync-registry --design-system <dir> --components <dir> [-o ui-registry.json]\n",
        "  helo ui build [path] [--target ...] [--emitter <path|.hplug>] [-o <out_dir>] [--json]\n",
        "  helo ui verify [path] [-o <out_dir>] [--json]\n",
        "  helo ui ir [path] [--json]\n",
        "  helo ui dump [path] [--width W] [--height H] [--click <label|id>] [--tap X,Y] [--json]\n",
        "  helo ui snap [path] -o <shot.png> [--tree <tree.json>] [--width W] [--height H] [--click <label|id>] [--json]\n",
    ));
}

fn parse_ui_flags(args: &[String]) -> (String, Option<String>, Option<String>, Option<PathBuf>, bool) {
    let (mut path, mut tgt, mut emitter, mut out, mut json) = (".".to_string(), None, None, None, false);
    let mut i = 0;
    while i < args.len() {
        match args[i].as_str() {
            "--target" | "-t" if i + 1 < args.len() => { tgt = Some(args[i + 1].clone()); i += 1; }
            "--emitter" if i + 1 < args.len() => { emitter = Some(args[i + 1].clone()); i += 1; }
            "-o" if i + 1 < args.len() => { out = Some(PathBuf::from(&args[i + 1])); i += 1; }
            "--json" => json = true,
            s if s.starts_with("--target=") => tgt = s.strip_prefix("--target=").map(str::to_string),
            s if s.starts_with("--emitter=") => emitter = s.strip_prefix("--emitter=").map(str::to_string),
            s if !s.starts_with('-') => path = s.to_string(),
            _ => {}
        }
        i += 1;
    }
    (path, tgt, emitter, out, json)
}

fn cmd_ui_init(args: &[String]) -> ExitCode {
    let (dir_str, tgt_opt, emitter_opt, _, _) = parse_ui_flags(args);
    if dir_str == "." && args.is_empty() {
        eprintln!("error: `helo ui init` requires a directory path");
        return ExitCode::from(1);
    }
    let root = Path::new(&dir_str);
    let name = root.file_name().and_then(|s| s.to_str()).unwrap_or("ui-app");
    let target = tgt_opt.as_deref().unwrap_or("react-ts");
    let _ = fs::create_dir_all(root.join("ui/entities"));
    let _ = fs::create_dir_all(root.join("ui/widgets"));
    let _ = fs::create_dir_all(root.join("ui/pages"));
    let emitter_json = emitter_opt.as_ref().map(|e| format!("\"{e}\"")).unwrap_or_else(|| "null".into());
    let manifest = format!(
        "{LB}\n  \"name\": \"{name}\",\n  \"version\": \"0.1.0\",\n  \"capabilities\": [\"ui\"],\n  \"frontend\": {LB}\n    \"backbone_dir\": \"ui\",\n    \"out_dir\": \"src/generated-ui\",\n    \"target\": \"{target}\",\n    \"emitter\": {emitter_json},\n    \"design_system\": \"@codernic/design-system\",\n    \"component_library\": \"@codernic/ui-components\",\n    \"registry\": \"ui-registry.json\"\n  {RB}\n{RB}\n"
    );
    let _ = fs::write(root.join("codernic-manifest.json"), manifest);
    let _ = fs::write(root.join("ui-registry.json"), "{\n  \"design_system\": \"@codernic/design-system\",\n  \"component_library\": \"@codernic/ui-components\",\n  \"tokens\": {},\n  \"components\": {}\n}\n");
    write_ui_starter_files(root);
    println!("\x1b[32;1mInitialized\x1b[0m Helonium UI backbone `{name}` in {}", root.display());
    ExitCode::SUCCESS
}

fn write_ui_starter_files(root: &Path) {
    let widget_src = format!(
        "use helo_ui::tokens::*;\nuse helo_ui::node::*;\nuse helo_ui::state::*;\n\npub struct HeaderProps {LB} pub title: str, pub status: AsyncState<i64, str> {RB}\n\n#[component(organism)]\npub fn header_banner(props: HeaderProps) -> VNode requires props.title.len() > 0 {LB}\n    let title = props.title;\n    match props.status {LB}\n        AsyncState::Idle => text(\"Ready\", ColorToken::Neutral500),\n        AsyncState::Loading => text(\"Loading\", ColorToken::Primary500),\n        AsyncState::Empty => text(\"Empty\", ColorToken::Neutral400),\n        AsyncState::Ready(_n) => stack2(StyleSpec::card_surface(), text(title, ColorToken::Neutral900), button(\"Continue\", A11yProps::label(\"Continue\"))),\n        AsyncState::Failed(err) => text(err, ColorToken::Error500),\n    {RB}\n{RB}\n"
    );
    let page_src = format!(
        "use helo_ui::tokens::*;\nuse helo_ui::node::*;\nuse widgets::header_banner::*;\n\npub struct HomePageProps {LB} pub heading: str {RB}\n\n#[component(page)]\npub fn home_page(props: HomePageProps) -> VNode {LB}\n    stack(StyleSpec::plain(), text(props.heading, ColorToken::Primary500))\n{RB}\n"
    );
    let _ = fs::write(root.join("ui/widgets/header_banner.hl"), widget_src);
    let _ = fs::write(root.join("ui/pages/home_page.hl"), page_src);
    let _ = fs::create_dir_all(root.join("ui/blueprints"));
    let ui_agents = "# Helonium UI — Project AI Contract\n\nWhen creating or editing UI in this project, ALWAYS use **Helonium UI** (Brick-First):\n1. Run `helo ui guide --json` and `helo ui catalog --json` to inspect registered design-system tokens & bricks.\n2. Declare new widgets/pages as XML (or JSON) blueprints using `<brick use=\"...\" />` and assemble via `helo ui assemble <bp.xml> --write --build`.\n3. Never write raw HTML/CSS or hand-edit `src/generated-ui/` (`O701`-`O708` enforced; verify with `helo ui verify --json`).\n";
    let bp_xml = "<component name=\"welcome_card\" level=\"organism\" layer=\"widgets\" requires=\"props.title.len() &gt; 0\">\n  <props><prop name=\"title\" type=\"str\"/></props>\n  <tree>\n    <card style=\"card_surface\">\n      <stack style=\"plain\">\n        <text expr=\"props.title\" color=\"Neutral900\"/>\n        <button text=\"Get Started\" a11y=\"Get started\"/>\n      </stack>\n    </card>\n  </tree>\n</component>\n";
    let _ = fs::write(root.join("ui/AGENTS.md"), ui_agents);
    let _ = fs::write(root.join("ui/blueprints/welcome.xml"), bp_xml);
}

pub fn cmd_ui_build(args: &[String]) -> ExitCode {
    let (path_str, tgt_opt, em_opt, out_opt, json_mode) = parse_ui_flags(args);
    let (project, _, _, _) = match check_project_mode(Path::new(&path_str), BuildMode::Prod) {
        Ok(res) => res,
        Err(e) => return print_compile_err(e, json_mode),
    };
    let fe = project.coc_manifest.as_ref().and_then(|m| m.frontend.as_ref());
    let tgt_str = tgt_opt.as_deref().or_else(|| fe.map(|f| f.target.as_str())).unwrap_or("react-ts");
    let em_ref = em_opt.as_deref().or_else(|| fe.and_then(|f| f.emitter.as_deref()));
    let target = match UiEmitterTarget::parse(tgt_str, em_ref) {
        Ok(t) => t,
        Err(e) => { eprintln!("error: {e}"); return ExitCode::from(1); }
    };
    let out_dir = out_opt.unwrap_or_else(|| {
        project.root_dir.join(fe.map(|f| f.out_dir.as_str()).unwrap_or("src/generated-ui"))
    });
    let ir = lower_project_to_ui_ir(&project);
    match emit_ui_to_dir(&ir, &target, &out_dir) {
        Ok(sum) => {
            if json_mode {
                println!("{LB}\"ok\":true,\"files_written\":{},\"bundle_blake3\":\"{}\",\"out_dir\":\"{}\"{RB}",
                    sum.files_written, sum.bundle_blake3, out_dir.display());
            } else {
                println!("\x1b[32;1mBuilt UI\x1b[0m `{tgt_str}` -> {} ({} files, blake3: {})",
                    out_dir.display(), sum.files_written, sum.bundle_blake3);
            }
            ExitCode::SUCCESS
        }
        Err(e) => { eprintln!("error: {e}"); ExitCode::from(1) }
    }
}

fn cmd_ui_verify(args: &[String]) -> ExitCode {
    let (path_str, _, _, out_opt, json_mode) = parse_ui_flags(args);
    let res = check_project_mode(Path::new(&path_str), BuildMode::Audit);
    let mut diags = match res {
        Ok((ref project, _, _, _)) => {
            if let Some(explicit_out) = out_opt {
                verify_out_dir_antidrift(&explicit_out)
            } else if project.coc_manifest.as_ref().and_then(|m| m.frontend.as_ref()).is_none() {
                verify_out_dir_antidrift(&project.root_dir.join("src/generated-ui"))
            } else {
                Vec::new()
            }
        }
        Err(e) => return print_compile_err(e, json_mode),
    };
    if !diags.is_empty() {
        let err = ProjectCompileError { source_map: helonium::span::SourceMap::new(), diags: std::mem::take(&mut diags) };
        return print_compile_err(err, json_mode);
    }
    if json_mode { println!("{LB}\"ok\":true,\"diagnostics\":[]{RB}"); }
    else { println!("\x1b[32;1mVerified UI\x1b[0m `{path_str}` (O001-O708 clean)"); }
    ExitCode::SUCCESS
}

fn cmd_ui_ir(args: &[String]) -> ExitCode {
    let (path_str, _, _, _, _) = parse_ui_flags(args);
    match check_project_mode(Path::new(&path_str), BuildMode::Prod) {
        Ok((project, _, _, _)) => {
            let ir = lower_project_to_ui_ir(&project);
            println!("{}", render_ui_ir_json(&ir));
            ExitCode::SUCCESS
        }
        Err(e) => print_compile_err(e, true),
    }
}

fn print_compile_err(e: ProjectCompileError, json_mode: bool) -> ExitCode {
    if json_mode {
        let djson = helonium::span::diagnostics_to_json_array(Some(&e.source_map), &e.diags);
        println!("{LB}\"ok\":false,\"diagnostics\":{djson}{RB}");
    } else {
        eprintln!("{}", e.render(true));
    }
    ExitCode::from(1)
}
