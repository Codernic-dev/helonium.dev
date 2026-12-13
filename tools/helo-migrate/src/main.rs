// Copyright (c) Tadeop. All rights reserved.
// Binary entrypoint for `helo-migrate`.

use std::process::ExitCode;

fn main() -> ExitCode {
    let args: Vec<String> = std::env::args().skip(1).collect();
    helo_migrate::cli::run_cli(&args)
}
