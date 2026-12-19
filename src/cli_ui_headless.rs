// SPDX-License-Identifier: Apache-2.0

use std::fs;
use std::path::{Path, PathBuf};
use std::process::ExitCode;

use helonium::check_project_mode;
use helonium::codegen::ui::headless_layout::{
    find_by_target, hit_test, layout_ui_module, render_layout_tree_json, LayoutNode,
};
use helonium::codegen::ui::headless_png::render_ui_png;
use helonium::loader::BuildMode;
use helonium::ui_ir::lower_project_to_ui_ir;

struct HeadlessOpts {
    path: String,
    out_png: PathBuf,
    tree_out: Option<PathBuf>,
    width: u32,
    height: u32,
    click: Option<String>,
    tap: Option<(u32, u32)>,
    json: bool,
}

fn parse_tap(raw: &str) -> Option<(u32, u32)> {
    let (x, y) = raw.split_once(',')?;
    Some((x.trim().parse().ok()?, y.trim().parse().ok()?))
}

fn parse_opts(args: &[String]) -> HeadlessOpts {
    let mut o = HeadlessOpts {
        path: ".".to_string(),
        out_png: PathBuf::from("ui-snapshot.png"),
        tree_out: None,
        width: 960,
        height: 640,
        click: None,
        tap: None,
        json: false,
    };
    let mut i = 0;
    while i < args.len() {
        match args[i].as_str() {
            "-o" | "--out" if i + 1 < args.len() => { o.out_png = PathBuf::from(&args[i + 1]); i += 1; }
            "--tree" if i + 1 < args.len() => { o.tree_out = Some(PathBuf::from(&args[i + 1])); i += 1; }
            "--width" if i + 1 < args.len() => { o.width = args[i + 1].parse().unwrap_or(960); i += 1; }
            "--height" if i + 1 < args.len() => { o.height = args[i + 1].parse().unwrap_or(640); i += 1; }
            "--click" if i + 1 < args.len() => { o.click = Some(args[i + 1].clone()); i += 1; }
            "--tap" if i + 1 < args.len() => { o.tap = parse_tap(&args[i + 1]); i += 1; }
            "--json" => o.json = true,
            s if !s.starts_with('-') => o.path = s.to_string(),
            _ => {}
        }
        i += 1;
    }
    o
}

fn resolve_hit<'a>(nodes: &'a [LayoutNode], o: &HeadlessOpts) -> Option<&'a LayoutNode> {
    if let Some(target) = o.click.as_deref() {
        return find_by_target(nodes, target);
    }
    if let Some((px, py)) = o.tap {
        return hit_test(nodes, px, py);
    }
    None
}

pub fn cmd_ui_dump(args: &[String]) -> ExitCode {
    let o = parse_opts(args);
    let (project, _, _, _) = match check_project_mode(Path::new(&o.path), BuildMode::Prod) {
        Ok(res) => res,
        Err(e) => {
            eprintln!("{}", e.render(true));
            return ExitCode::from(1);
        }
    };
    let ir = lower_project_to_ui_ir(&project);
    let nodes = layout_ui_module(&ir, o.width, o.height);
    let hit = resolve_hit(&nodes, &o);
    let json = render_layout_tree_json(&ir.project_name, &nodes, hit, o.width, o.height);
    println!("{json}");
    ExitCode::SUCCESS
}

pub fn cmd_ui_snap(args: &[String]) -> ExitCode {
    let o = parse_opts(args);
    let (project, _, _, _) = match check_project_mode(Path::new(&o.path), BuildMode::Prod) {
        Ok(res) => res,
        Err(e) => {
            eprintln!("{}", e.render(true));
            return ExitCode::from(1);
        }
    };
    let ir = lower_project_to_ui_ir(&project);
    let preview_nodes = layout_ui_module(&ir, o.width, o.height);
    let hit_id = resolve_hit(&preview_nodes, &o).map(|n| n.id.clone());
    let (png, nodes) = render_ui_png(&ir, o.width, o.height, hit_id.as_deref());
    if let Some(parent) = o.out_png.parent().filter(|p| !p.as_os_str().is_empty()) {
        let _ = fs::create_dir_all(parent);
    }
    if let Err(e) = fs::write(&o.out_png, &png) {
        eprintln!("error writing `{}`: {e}", o.out_png.display());
        return ExitCode::from(1);
    }
    let hit = resolve_hit(&nodes, &o);
    let tree_json = render_layout_tree_json(&ir.project_name, &nodes, hit, o.width, o.height);
    if let Some(tp) = &o.tree_out {
        let _ = fs::write(tp, &tree_json);
    }
    if o.json {
        println!(
            "{{\"ok\":true,\"png\":\"{}\",\"bytes\":{},\"width\":{},\"height\":{},\"components\":{},\"hit\":{}}}",
            o.out_png.display(), png.len(), o.width, o.height, nodes.len(),
            hit.map_or_else(|| "null".to_string(), |n| format!("\"{}\"", n.id))
        );
    } else {
        println!(
            "\x1b[32;1mRendered UI snapshot\x1b[0m -> {} ({} bytes, {}x{}, {} component(s))",
            o.out_png.display(), png.len(), o.width, o.height, nodes.len()
        );
    }
    ExitCode::SUCCESS
}
