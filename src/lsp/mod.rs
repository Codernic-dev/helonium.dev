// SPDX-License-Identifier: Apache-2.0

pub mod analysis;
pub mod completions;
pub mod framing;
pub mod params;
pub mod rpc;
pub mod semantic_actions;
pub mod semantic_complete;
pub mod semantic_nav;
pub mod semantic_refs;
pub mod session;
mod session_handlers;
pub mod workspace;

pub use framing::{read_lsp_message, write_lsp_message};
pub use session::LspSession;

pub fn run_stdio() -> i32 {
    let stdin = std::io::stdin();
    let stdout = std::io::stdout();
    let mut reader = stdin.lock();
    let mut writer = stdout.lock();
    let mut session = LspSession::new();

    loop {
        match read_lsp_message(&mut reader) {
            Ok(Some(msg)) => {
                let responses = session.handle_message(&msg);
                for resp in responses {
                    let _ = write_lsp_message(&mut writer, &resp);
                }
                if session.should_exit() {
                    break;
                }
            }
            Ok(None) => break,
            Err(_) => return 1,
        }
    }
    0
}
