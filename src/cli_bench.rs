// SPDX-License-Identifier: Apache-2.0

use std::fmt::Write;
use std::path::Path;
use std::process::ExitCode;
use std::time::Instant;

use helonium::codegen::jit::execute_verified_hosted_module;
use helonium::codegen::Target;
use helonium::loader::BuildMode;
use helonium::{compile_benchmark_source, compile_verified_hosted_jit, compile_verified_project_hosted_jit};

pub fn cmd_bench(args: &[String]) -> ExitCode {
    if args.first().map(|s| s.as_str()) == Some("kernels") {
        return cmd_bench_kernels(&args[1..]);
    }
    if args.first().map(|s| s.as_str()) == Some("loc") {
        return cmd_bench_compiler(&args[1..]);
    }
    if let Some(first) = args.first() {
        if !first.starts_with('-') && first.parse::<usize>().is_err() {
            return cmd_bench_file(Path::new(first), &args[1..]);
        }
    }
    cmd_bench_compiler(args)
}

fn generate_bench_source(approx_lines: usize) -> String {
    let num_funcs = (approx_lines / 5).max(10);
    let mut out = String::with_capacity(approx_lines * 45);
    out.push_str("fn kernel_0(x: i64) -> i64 { x + 1 }\n");
    for i in 1..num_funcs {
        let _ = write!(out, "fn kernel_{}(x: i64) -> i64 {{\n    let a = kernel_{}(x) + {};\n    let b = a * 2 - 1;\n    b + (x % 255)\n}}\n", i, i - 1, i % 17);
    }
    let _ = write!(out, "fn main() -> i64 {{\n    kernel_{}(42)\n}}\n", num_funcs - 1);
    out
}

fn cmd_bench_compiler(args: &[String]) -> ExitCode {
    let json_mode = args.iter().any(|a| a == "--json");
    let loc: usize = args.iter().find(|s| !s.starts_with('-')).and_then(|s| s.parse().ok()).unwrap_or(20000);
    if !json_mode {
        println!("Benchmarking Helonium single-file compiler on ~{loc} LOC synthetic module...");
    }
    match compile_benchmark_source(&generate_bench_source(loc), Target::host()) {
        Ok(art) => {
            let t = &art.timings;
            if json_mode {
                println!("{{\"loc\":{loc},\"actual_lines\":{},\"total_ms\":{:.3},\"lines_per_sec\":{:.0},\"lex_ms\":{:.3},\"parse_ms\":{:.3},\"sema_borrow_ms\":{:.3},\"ir_lower_ms\":{:.3},\"codegen_ms\":{:.3},\"binary_bytes\":{}}}",
                    t.lines, t.total.as_secs_f64() * 1000.0, t.lines_per_sec(),
                    t.lex.as_secs_f64() * 1000.0, t.parse.as_secs_f64() * 1000.0,
                    t.sema_borrow.as_secs_f64() * 1000.0, t.ir_lower.as_secs_f64() * 1000.0,
                    t.codegen.as_secs_f64() * 1000.0, art.binary.len());
            } else {
                println!("\x1b[32;1mCompiled\x1b[0m {} LOC in {:.2}ms ({:.0} lines/s) [binary: {} bytes]",
                    t.lines, t.total.as_secs_f64() * 1000.0, t.lines_per_sec(), art.binary.len());
            }
            ExitCode::SUCCESS
        }
        Err(diags) => { eprintln!("bench failed: {diags:?}"); ExitCode::from(1) }
    }
}

fn parse_u64_flag(args: &[String], flag: &str, default: u64) -> u64 {
    args.windows(2).find(|w| w[0] == flag).and_then(|w| w[1].parse().ok()).unwrap_or(default)
}

fn cmd_bench_file(path: &Path, args: &[String]) -> ExitCode {
    let iters = parse_u64_flag(args, "--iters", 5).max(1) as usize;
    let json_mode = args.iter().any(|a| a == "--json");
    let profile = args.iter().any(|a| a == "--profile");
    let (timings, blob, _) = match compile_verified_project_hosted_jit(path, BuildMode::Prod) {
        Ok(res) => res,
        Err(e) => { eprintln!("{}", e.render(true)); return ExitCode::from(1); }
    };
    helonium::rt::set_suppress_jit_stdout(true);
    let _ = execute_verified_hosted_module(&blob);
    let mut samples_ms = Vec::with_capacity(iters);
    for _ in 0..iters {
        let t0 = Instant::now();
        let _ = execute_verified_hosted_module(&blob);
        samples_ms.push(t0.elapsed().as_secs_f64() * 1000.0);
    }
    helonium::rt::set_suppress_jit_stdout(false);
    samples_ms.sort_by(|a, b| a.total_cmp(b));
    let (min, med, p95) = (samples_ms[0], samples_ms[iters / 2], samples_ms[((iters * 95) / 100).min(iters - 1)]);
    let mean = samples_ms.iter().sum::<f64>() / iters as f64;
    if json_mode {
        println!(
            "{{\"path\":\"{}\",\"iters\":{iters},\"compile_ms\":{:.3},\"min_ms\":{min:.3},\"median_ms\":{med:.3},\"p95_ms\":{p95:.3},\"mean_ms\":{mean:.3},\"lex_ms\":{:.3},\"parse_ms\":{:.3},\"sema_ms\":{:.3},\"ir_ms\":{:.3},\"codegen_ms\":{:.3}}}",
            path.display(), timings.total.as_secs_f64() * 1000.0,
            timings.lex.as_secs_f64() * 1000.0, timings.parse.as_secs_f64() * 1000.0,
            timings.sema_borrow.as_secs_f64() * 1000.0, timings.ir_lower.as_secs_f64() * 1000.0,
            timings.codegen.as_secs_f64() * 1000.0
        );
    } else {
        println!("Bench `{}` ({iters} iters): min={min:.3}ms median={med:.3}ms p95={p95:.3}ms mean={mean:.3}ms", path.display());
        if profile {
            println!("  compile={:.2}ms (lex={:.2} parse={:.2} sema={:.2} ir={:.2} codegen={:.2})",
                timings.total.as_secs_f64() * 1000.0, timings.lex.as_secs_f64() * 1000.0,
                timings.parse.as_secs_f64() * 1000.0, timings.sema_borrow.as_secs_f64() * 1000.0,
                timings.ir_lower.as_secs_f64() * 1000.0, timings.codegen.as_secs_f64() * 1000.0);
        }
    }
    ExitCode::SUCCESS
}

fn kernel_bench_src(rows: usize, cols: usize, iters: usize, call_expr: &str) -> String {
    let w_bytes = rows * ((cols + 3) >> 2);
    format!(
        "fn main() -> i64 {{\n\
         \x20   let mut wb = Bytes::with_capacity({w_bytes}); let mut xb = Bytes::with_capacity({cols}); let mut ob = Bytes::with_capacity({});\n\
         \x20   let mut i = 0; while i < {w_bytes} {{ wb.push(90); i += 1; }}\n\
         \x20   i = 0; while i < {cols} {{ xb.push((i % 13) + 1); i += 1; }}\n\
         \x20   i = 0; while i < {} {{ ob.push(0); i += 1; }}\n\
         \x20   let ws = wb.as_slice(); let xs = xb.as_i8_slice();\n\
         \x20   {call_expr};\n\
         \x20   let t0 = time::monotonic_ns();\n\
         \x20   let mut it = 0; while it < {iters} {{ {call_expr}; it += 1; }}\n\
         \x20   let us = (time::monotonic_ns() - t0) / 1000;\n\
         \x20   if us < 1 {{ 1 }} else {{ us }}\n}}\n",
        rows * 4, rows * 4
    )
}

fn ternary_ref_scalar(w: &[u8], x: &[i8], out: &mut [i32], rows: usize, cols: usize) {
    let stride = (cols + 3) >> 2;
    for (r, slot) in out.iter_mut().enumerate().take(rows) {
        let row = &w[r * stride..(r + 1) * stride];
        let mut acc = 0i32;
        for (c, &xv) in x.iter().enumerate().take(cols) {
            let code = (row[c >> 2] >> ((c & 3) * 2)) & 3;
            if code == 1 { acc += xv as i32; } else if code == 2 { acc -= xv as i32; }
        }
        *slot = acc;
    }
}

fn run_jit_us(src: &str) -> Result<f64, String> {
    let (_, blob) = compile_verified_hosted_jit(src).map_err(|d| format!("{d:?}"))?;
    let us = execute_verified_hosted_module(&blob)?.max(1);
    Ok(us as f64 / 1000.0)
}

fn cmd_bench_kernels(args: &[String]) -> ExitCode {
    let rows = parse_u64_flag(args, "--rows", 256).max(1) as usize;
    let cols = parse_u64_flag(args, "--cols", 1024).max(1) as usize;
    let threads = parse_u64_flag(args, "--threads", 4).max(1) as usize;
    let iters = parse_u64_flag(args, "--iters", 50).max(1) as usize;
    let json_mode = args.iter().any(|a| a == "--json");
    let src_1t = kernel_bench_src(rows, cols, iters, &format!("simd::ternary_matvec(ws, xs, ob.as_mut_i32_slice(), {rows}, {cols})"));
    let src_par = kernel_bench_src(rows, cols, iters, &format!("simd::ternary_matvec_par(ws, xs, ob.as_mut_i32_slice(), {rows}, {cols}, {threads})"));
    let (Ok(h1_ms), Ok(hp_ms)) = (run_jit_us(&src_1t), run_jit_us(&src_par)) else {
        eprintln!("kernel benchmark JIT execution failed");
        return ExitCode::from(1);
    };
    let (w, x) = (vec![90u8; rows * ((cols + 3) >> 2)], vec![7i8; cols]);
    let mut ref_out = vec![0i32; rows];
    let t_ref = Instant::now();
    for _ in 0..iters { ternary_ref_scalar(&w, &x, &mut ref_out, rows, cols); }
    let ref_ms = t_ref.elapsed().as_secs_f64() * 1000.0;
    let ops = (rows * cols * iters) as f64;
    let (g1, gp, gr) = (ops / (h1_ms * 1e6), ops / (hp_ms * 1e6), ops / (ref_ms.max(1e-6) * 1e6));
    let speedup = ref_ms / h1_ms.min(hp_ms).max(1e-6);
    if json_mode {
        println!("{{\"rows\":{rows},\"cols\":{cols},\"threads\":{threads},\"iters\":{iters},\"helo_1t_ms\":{h1_ms:.3},\"helo_1t_gops\":{g1:.3},\"helo_par_ms\":{hp_ms:.3},\"helo_par_gops\":{gp:.3},\"rust_ref_ms\":{ref_ms:.3},\"rust_ref_gops\":{gr:.3},\"speedup_vs_ref\":{speedup:.2}}}");
    } else {
        println!("BitNet {rows}x{cols} x {iters} iters ({:.2}M ops):", ops / 1e6);
        println!("  helo 1-thread  : {h1_ms:.3} ms ({g1:.2} Gops/s)");
        println!("  helo {threads}-thread  : {hp_ms:.3} ms ({gp:.2} Gops/s)");
        println!("  rust ref scalar: {ref_ms:.3} ms ({gr:.2} Gops/s) | best speedup: {speedup:.2}x");
    }
    ExitCode::SUCCESS
}
