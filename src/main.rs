// SPDX-License-Identifier: Apache-2.0

mod cli_args;
mod cli_bench;
mod cli_bundle;
mod cli_cmds;
mod cli_dx;
mod cli_mutate;
mod cli_ui;
mod cli_ui_brick;
mod cli_ui_sync;

use std::path::Path;
use std::process::ExitCode;
use std::time::Instant;

use cli_args::print_timings;
use helonium::loader::TestFilter;
use helonium::{check_project, run_project_jit, test_project_jit_filtered};

fn main() -> ExitCode {
    if let Some(code) = cli_mutate::maybe_worker_exit() {
        return code;
    }
    let args: Vec<String> = std::env::args().skip(1).collect();
    if args.is_empty() || args[0] == "-h" || args[0] == "--help" || args[0] == "help" {
        print_help();
        return ExitCode::SUCCESS;
    }
    if args[0] == "-V" || args[0] == "--version" || args[0] == "version" {
        let ver = env!("CARGO_PKG_VERSION");
        let sha = option_env!("HELO_GIT_SHA").unwrap_or("source");
        if args.iter().any(|a| a == "--json") {
            println!("{{\"name\":\"helo\",\"version\":\"{ver}\",\"git_sha\":\"{sha}\"}}");
        } else {
            println!("Helonium (helo) v{ver} ({sha})");
        }
        return ExitCode::SUCCESS;
    }
    match args[0].as_str() {
        "run" => cmd_run(&args[1..]),
        "build" => cli_args::cmd_build(&args[1..]),
        "check" => cmd_check(&args[1..]),
        "fix" => helonium::fix::cmd_fix(&args[1..]),
        "test" => cmd_test(&args[1..]),
        "fmt" => cli_dx::cmd_fmt(&args[1..]),
        "ast" => cli_dx::cmd_ast(&args[1..]),
        "lsp" => cli_dx::cmd_lsp(&args[1..]),
        "mcp" => cli_dx::cmd_mcp(&args[1..]),
        "oracle" => cli_cmds::cmd_oracle(&args[1..]),
        "init" => cli_cmds::cmd_init(&args[1..]),
        "pack" => cli_cmds::cmd_pack(&args[1..]),
        "symbols" => cli_cmds::cmd_symbols(&args[1..]),
        "sdk" => cli_cmds::cmd_sdk(&args[1..]),
        "migrate" => cli_dx::cmd_migrate(&args[1..]),
        "bench" => cli_bench::cmd_bench(&args[1..]),
        "bundle" => cli_bundle::cmd_bundle(&args[1..]),
        "inspect" => cli_bundle::cmd_inspect(&args[1..]),
        "ui" => cli_ui::cmd_ui(&args[1..]),
        "targets" => cli_args::cmd_targets(),
        other => {
            eprintln!("unknown subcommand `{}`\n", other);
            print_help();
            ExitCode::from(1)
        }
    }
}

fn print_help() {
    println!(
        concat!(
            "\x1b[1;36mHelonium (helo) v", env!("CARGO_PKG_VERSION"), "\x1b[0m — Zero-LLVM Native Compiler (Capabilities, Oracles, W^X JIT, Plugins, SDK)\n",
            "Zero external crates. Pure std. Built-in `ai`, `argon`, `crypto`, `fs`, `cli`, `json`, `db`, `http`, `async`, `plugin`.\n\n",
            "\x1b[1mUSAGE:\x1b[0m\n",
            "  helo run    [path] [--receipt <out.json>] [-- <args...>]  Execute project or .hl file (W^X JIT + Receipt)\n",
            "  helo build  [path] [-o out] [--target <t>] [--plugin]     Emit standalone native binary or .hplug capsule\n",
            "  helo ui     <init|catalog|assemble|guide|sync-registry|build|verify|ir>  Typed UI compiler & static checks O701-O708\n",
            "  helo check  [path] [--json]                             Typecheck + NLL Borrow-check + Oracles\n",
            "  helo test   [path] [--unit | --integ | --e2e | --all] [--json]  3-tier hermetic test pyramid via JIT\n",
            "  helo fmt    [path] [--check]                              Canonical deterministic formatting\n",
            "  helo ast    <path> [--json | --from-json]                 Export/import canonical AST JSON\n",
            "  helo lsp                                                  Zero-dependency JSON-RPC 2.0 language server\n",
            "  helo mcp [--read-only]                                    Model Context Protocol (MCP) agent gateway server\n",
            "  helo oracle [path] [--json]                               Full Clean-Architecture, capability & structure audit\n",
            "  helo init   <dir>  [--lib | --app]                        Scaffold a Clean-Architecture project\n",
            "  helo pack   [path] [--cpk | --caf] [-o out]               Build deterministic BLAKE3 bundle\n",
            "  helo bundle [path] [--universal] [-o out.caf]             Build-once universal multi-device .caf v2 bundle\n",
            "  helo inspect <app.caf> [--json]                           Verify and inspect universal .caf v2 bundle\n",
            "  helo targets                                              List all native CPU, WASM32, and GPU targets\n",
            "  helo symbols [path] [--json]                              Export symbol table & port contract ABI hashes\n",
            "  helo sdk    [bindings|bindgen] [path] [-o dir]            Emit C .h, Rust FFI, TS, and C bindings\n",
            "  helo migrate <audit|convert|bridge|verify> [args...]      Migrate Rust crates to Helonium (via helo-migrate)\n",
            "  helo bench  [loc | <file.hl> | kernels] [--json]        Benchmark compiler, app JIT, or BitNet SIMD kernels\n",
        )
    );
}


fn write_receipt(rpath: &str, path: &Path, code: i32, elapsed_ms: u64) {
    let name = path.file_name().and_then(|s| s.to_str()).unwrap_or("project");
    match helonium::rt::receipt::write_execution_receipt(Path::new(rpath), name, code, elapsed_ms) {
        Ok(digest) => println!("\x1b[32;1mReceipt\x1b[0m written to {} (blake3: {})", rpath, digest),
        Err(e) => eprintln!("error writing receipt: {}", e),
    }
}

fn cmd_run(args: &[String]) -> ExitCode {
    helonium::rt::receipt::reset_receipt_telemetry();
    let (mut receipt_out, mut target, mut program_args) = (None, ".", Vec::new());
    let mut i = 0;
    while i < args.len() {
        if args[i] == "--receipt" && i + 1 < args.len() { receipt_out = Some(args[i + 1].as_str()); i += 2; continue; }
        if args[i] == "--" { program_args = args[i + 1..].to_vec(); break; }
        if !args[i].starts_with('-') { target = &args[i]; }
        i += 1;
    }
    let t0 = Instant::now();
    let path = Path::new(target);
    if target.ends_with(".caf") && path.is_file() {
        return cli_bundle::run_caf_bundle_cli(path, &program_args, receipt_out);
    }
    match run_project_jit(path, program_args) {
        Ok((timings, code)) => {
            let elapsed_ms = t0.elapsed().as_millis() as u64;
            print_timings("Executed", target, Some(&format!("exit status: {}", code)), &timings);
            if let Some(rpath) = receipt_out { write_receipt(rpath, path, code, elapsed_ms); }
            ExitCode::from(code as u8)
        }
        Err(e) => { eprintln!("{}", e.render(true)); ExitCode::from(1) }
    }
}

fn cmd_check(args: &[String]) -> ExitCode {
    let json_mode = args.iter().any(|a| a == "--json");
    let target = args.iter().find(|s| !s.starts_with('-')).map(|s| s.as_str()).unwrap_or(".");
    match check_project(Path::new(target)) {
        Ok((timings, _, report)) => {
            if json_mode {
                println!(
                    "{{\"ok\":true,\"diagnostics\":[],\"holes\":[],\"oracle\":{},\"elapsed_ms\":{:.3}}}",
                    report.render_json(),
                    timings.total.as_secs_f64() * 1000.0
                );
            } else {
                print_timings("Checked + Oracles", target, None, &timings);
            }
            ExitCode::SUCCESS
        }
        Err(e) => {
            if json_mode {
                let djson = helonium::span::diagnostics_to_json_array(Some(&e.source_map), &e.diags);
                let holes = helonium::sema::holes::take_last_holes();
                let hjson = helonium::sema::holes_to_json(&holes, Some(&e.source_map));
                println!("{{\"ok\":false,\"diagnostics\":{djson},\"holes\":{hjson}}}");
            } else {
                eprintln!("{}", e.render(true));
            }
            ExitCode::from(1)
        }
    }
}

fn cmd_test(args: &[String]) -> ExitCode {
    if args.iter().any(|a| a == "--fuzz") { return helonium::contract_fuzz::cmd_fuzz(args); }
    if args.iter().any(|a| a == "--mutate") { return cli_mutate::cmd_test_mutate(args); }
    let json_mode = args.iter().any(|a| a == "--json");
    let (mut filter, mut target) = (TestFilter::All, ".");
    for arg in args {
        match arg.as_str() {
            "--unit" => filter = TestFilter::Unit,
            "--integ" => filter = TestFilter::Integ,
            "--e2e" => filter = TestFilter::E2e,
            "--all" => filter = TestFilter::All,
            s if !s.starts_with('-') => target = s,
            _ => {}
        }
    }
    if json_mode { helonium::rt::set_suppress_jit_stdout(true); }
    let res = test_project_jit_filtered(Path::new(target), filter);
    if json_mode { helonium::rt::set_suppress_jit_stdout(false); }
    match res {
        Ok((timings, report, code)) => {
            if json_mode {
                println!("{}", helonium::verify::test_report_to_json(code == 0, code, report.test_count, report.mock_count, &[], None));
            } else {
                print_timings("Tested", target, Some(&format!("{} test(s), {} mock(s)", report.test_count, report.mock_count)), &timings);
            }
            ExitCode::from(code as u8)
        }
        Err(e) => {
            if json_mode {
                println!("{}", helonium::verify::test_report_to_json(false, 1, 0, 0, &e.diags, Some(&e.source_map)));
            } else {
                eprintln!("{}", e.render(true));
            }
            ExitCode::from(1)
        }
    }
}


