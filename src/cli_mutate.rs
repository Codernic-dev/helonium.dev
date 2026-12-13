// SPDX-License-Identifier: Apache-2.0

use std::path::Path;
use std::process::ExitCode;

use helonium::loader::mutate::run_mutation_on_project;

pub fn maybe_worker_exit() -> Option<ExitCode> {
    if std::env::var_os("HELO_SANDBOX_WORKER").is_some() {
        return Some(ExitCode::from(helonium::rt::plugin_os_sandbox::run_sandbox_worker_main() as u8));
    }
    if std::env::var_os("HELO_UNIT_WORKER").is_some() {
        return Some(ExitCode::from(helonium::verify::unit_isolated::run_unit_worker_main() as u8));
    }
    None
}

fn passes_mutate_gate(rep: &helonium::loader::mutate::MutationReport, min_score: f64) -> bool {
    let all_compile_err = rep.total > 0 && rep.compile_errors == rep.total;
    !all_compile_err && rep.score() + 1e-9 >= min_score
}

pub fn cmd_test_mutate(args: &[String]) -> ExitCode {
    let json_mode = args.iter().any(|a| a == "--json");
    let mut target = ".";
    let mut min_score = 0.0f64;
    let mut i = 0;
    while i < args.len() {
        if args[i] == "--min-score" && i + 1 < args.len() {
            min_score = args[i + 1].parse::<f64>().unwrap_or(0.0);
            i += 2;
            continue;
        }
        if !args[i].starts_with('-') { target = &args[i]; }
        i += 1;
    }
    match run_mutation_on_project(Path::new(target), 64) {
        Ok(rep) => {
            if json_mode {
                println!("{}", rep.render_json());
            } else {
                println!(
                    "Mutants: {} total, {} killed, {} survived, {} compile_errors, score={:.2}%",
                    rep.total, rep.killed, rep.survived, rep.compile_errors, rep.score() * 100.0
                );
            }
            if passes_mutate_gate(&rep, min_score) { ExitCode::SUCCESS } else { ExitCode::from(1) }
        }
        Err(e) => {
            if json_mode { println!("{{\"error\":\"{}\"}}", helonium::rt::json::escape_json_string(&e)); }
            else { eprintln!("mutate error: {e}"); }
            ExitCode::from(1)
        }
    }
}

#[cfg(test)]
mod tests {
    use super::passes_mutate_gate;
    use helonium::loader::mutate::MutationReport;

    #[test]
    fn rejects_min_score_when_all_mutants_fail_to_compile() {
        let rep = MutationReport { total: 64, killed: 0, survived: 0, compile_errors: 64, survivors: Vec::new() };
        assert!(!passes_mutate_gate(&rep, 0.0));
        assert!(!passes_mutate_gate(&rep, 0.8));
    }
}
