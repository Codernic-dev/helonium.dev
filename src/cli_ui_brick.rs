// SPDX-License-Identifier: Apache-2.0

use std::fs;
use std::path::PathBuf;
use std::process::ExitCode;
use helonium::loader::ui_roles::{load_ui_registry, UiComponentEntry};
use helonium::ui_ir::blueprint::{assemble_blueprint_to_helo, parse_blueprint_str};
use helonium::ui_ir::json::esc_json;
use helonium::ui_ir::lower_types::to_kebab_case;

pub fn cmd_ui_catalog(args: &[String]) -> ExitCode {
    let (mut root, mut reg_rel, mut level, mut search, mut json_mode) = (PathBuf::from("."), None, None, None, false);
    let mut i = 0;
    while i < args.len() {
        match args[i].as_str() {
            "--registry" if i + 1 < args.len() => { reg_rel = Some(args[i + 1].clone()); i += 1; }
            "--level" if i + 1 < args.len() => { level = Some(args[i + 1].clone()); i += 1; }
            "--search" if i + 1 < args.len() => { search = Some(args[i + 1].to_ascii_lowercase()); i += 1; }
            "--json" => json_mode = true,
            s if !s.starts_with('-') => root = PathBuf::from(s),
            _ => {}
        }
        i += 1;
    }
    let reg = load_ui_registry(&root, reg_rel.as_deref());
    let bricks: Vec<&UiComponentEntry> = reg.components.values().filter(|c| {
        level.as_deref().is_none_or(|l| c.atomic_level == l)
            && search.as_deref().is_none_or(|q| c.name.to_ascii_lowercase().contains(q))
    }).collect();
    if json_mode {
        let items: Vec<String> = bricks.iter().map(|c| {
            format!("{{\"name\":\"{}\",\"level\":\"{}\",\"package\":\"{}\",\"export\":\"{}\"}}",
                esc_json(&c.name), esc_json(&c.atomic_level), esc_json(&c.package), esc_json(&c.export_name))
        }).collect();
        println!("{{\"design_system\":\"{}\",\"component_library\":\"{}\",\"tokens_count\":{},\"bricks\":[{}]}}",
            esc_json(&reg.design_system), esc_json(&reg.component_library), reg.tokens.len(), items.join(","));
    } else {
        println!("Helonium UI Brick Catalog ({} tokens, {} bricks matched):", reg.tokens.len(), bricks.len());
        for c in bricks.iter().take(40) {
            println!("  [{}] {}  ({}:{})", c.atomic_level, c.name, c.package, c.export_name);
        }
    }
    ExitCode::SUCCESS
}

struct AssembleOpts {
    bp_path: Option<PathBuf>,
    proj: PathBuf,
    reg_rel: Option<String>,
    write: bool,
    build: bool,
    json: bool,
}

fn parse_assemble_opts(args: &[String]) -> AssembleOpts {
    let mut opts = AssembleOpts { bp_path: None, proj: PathBuf::from("."), reg_rel: None, write: false, build: false, json: false };
    let mut i = 0;
    while i < args.len() {
        match args[i].as_str() {
            "--project" | "-p" if i + 1 < args.len() => { opts.proj = PathBuf::from(&args[i + 1]); i += 1; }
            "--registry" if i + 1 < args.len() => { opts.reg_rel = Some(args[i + 1].clone()); i += 1; }
            "--write" => opts.write = true,
            "--build" => { opts.write = true; opts.build = true; }
            "--json" => opts.json = true,
            s if !s.starts_with('-') && opts.bp_path.is_none() => opts.bp_path = Some(PathBuf::from(s)),
            _ => {}
        }
        i += 1;
    }
    opts
}

pub fn cmd_ui_assemble(args: &[String]) -> ExitCode {
    let opts = parse_assemble_opts(args);
    let Some(bp_file) = opts.bp_path else {
        return emit_err(&["`helo ui assemble <blueprint.xml|json>` requires a blueprint path".into()], opts.json);
    };
    let Ok(raw) = fs::read_to_string(&bp_file) else {
        return emit_err(&[format!("cannot read blueprint `{}`", bp_file.display())], opts.json);
    };
    let bp = match parse_blueprint_str(&raw) {
        Ok(b) => b,
        Err(e) => return emit_err(&[e], opts.json),
    };
    let reg = load_ui_registry(&opts.proj, opts.reg_rel.as_deref());
    let hl = match assemble_blueprint_to_helo(&bp, &reg) {
        Ok(code) => code,
        Err(errs) => return emit_err(&errs, opts.json),
    };
    let slice_seg = if bp.slice.is_empty() { String::new() } else { format!("{}/", bp.slice) };
    let out_rel = format!("ui/{}/{}{}.hl", bp.layer, slice_seg, to_kebab_case(&bp.name).replace('-', "_"));
    if opts.write {
        let dest = opts.proj.join(&out_rel);
        if let Some(par) = dest.parent() { let _ = fs::create_dir_all(par); }
        if let Err(e) = fs::write(&dest, hl.as_bytes()) {
            return emit_err(&[format!("failed writing `{}`: {e}", dest.display())], opts.json);
        }
    }
    if opts.json {
        println!("{{\"ok\":true,\"written\":{},\"path\":\"{}\",\"source\":\"{}\"}}", opts.write, esc_json(&out_rel), esc_json(&hl));
    } else if opts.write { println!("\x1b[32;1mAssembled\x1b[0m {out_rel}"); } else { print!("{hl}"); }
    if opts.build { return super::cli_ui::cmd_ui_build(&[opts.proj.to_string_lossy().into_owned()]); }
    ExitCode::SUCCESS
}

pub fn cmd_ui_guide(args: &[String]) -> ExitCode {
    let mut root = PathBuf::from(".");
    let mut json_mode = false;
    for a in args {
        if a == "--json" { json_mode = true; }
        else if !a.starts_with('-') { root = PathBuf::from(a); }
    }
    let reg = load_ui_registry(&root, None);
    let sample_xml = "<component name=\"order_card\" level=\"organism\" layer=\"widgets\" slice=\"orders\" requires=\"props.title.len() &gt; 0\"><props><prop name=\"title\" type=\"str\"/></props><tree><card style=\"card_surface\"><stack style=\"plain\"><text expr=\"props.title\" color=\"Neutral900\"/><brick use=\"Button\" a11y=\"Submit order\"/></stack></card></tree></component>";
    let bricks: Vec<String> = reg.components.keys().take(12).cloned().collect();
    if json_mode {
        let bjson: Vec<String> = bricks.iter().map(|b| format!("\"{}\"", esc_json(b))).collect();
        println!("{{\"framework\":\"Helonium UI\",\"workflow\":[\"helo ui catalog --json\",\"author XML or JSON blueprint\",\"helo ui assemble <file> --write --build\",\"helo ui verify --json\"],\"fsd_layers\":[\"shared\",\"entities\",\"features\",\"widgets\",\"pages\",\"app\"],\"oracles\":[\"O701\",\"O702\",\"O703\",\"O704\",\"O705\",\"O706\",\"O707\",\"O708\"],\"top_bricks\":[{}],\"primary_xml_example\":\"{}\"}}",
            bjson.join(","), esc_json(sample_xml));
    } else {
        println!("Helonium UI Guide — Mandatory Brick-First Workflow:");
        println!("  1. Discover bricks: `helo ui catalog --json` ({} registered)", reg.components.len());
        println!("  2. Write XML/JSON tree contract (prefer <brick use=\"...\" /> over reinventing atoms)");
        println!("  3. Assemble & compile: `helo ui assemble <bp.xml> --write --build`");
        println!("  4. Verify anti-drift & O701-O708: `helo ui verify --json`");
    }
    ExitCode::SUCCESS
}

fn emit_err(errs: &[String], json_mode: bool) -> ExitCode {
    if json_mode {
        let items: Vec<String> = errs.iter().map(|e| format!("\"{}\"", esc_json(e))).collect();
        println!("{{\"ok\":false,\"errors\":[{}]}}", items.join(","));
    } else {
        for e in errs { eprintln!("error: {e}"); }
    }
    ExitCode::from(1)
}
