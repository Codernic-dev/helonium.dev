// SPDX-License-Identifier: Apache-2.0

use std::path::Path;
use helonium::codegen::Target;
use helonium::fmt::format_source;
use helonium::lsp::{read_lsp_message, write_lsp_message, LspSession};
use helonium::{check_source, compile_project, compile_project_with_opts};

#[test]
fn v07_standalone_linux_syscall_binary_without_helo_host() {
    let tmp = std::env::temp_dir().join(format!("helo_v07_t1_{}", std::process::id()));
    let _ = std::fs::create_dir_all(&tmp);
    let src = "#[capabilities(fs)]\nfn main() -> i64 {\n    let p = \"v07_file.txt\";\n    let ok = fs::write(p, \"helo_77\");\n    if !ok { return 1; }\n    if !fs::exists(p) { return 2; }\n    let s = fs::read_to_string(p);\n    if s != \"helo_77\" { return 3; }\n    let _ = fs::remove(p);\n    77\n}\n";
    std::fs::write(tmp.join("main.hl"), src).unwrap();
    let old_env = std::env::var("HELO_HOST_BIN").ok();
    std::env::remove_var("HELO_HOST_BIN");
    let (x64_art, _, _) = compile_project(&tmp, Target::LinuxX64).expect("cross linux-x64 failed");
    assert!(x64_art.binary.len() < 65_536, "linux-x64 binary too large: {}", x64_art.binary.len());
    let res = compile_project(&tmp, Target::host());
    if let Some(v) = old_env { std::env::set_var("HELO_HOST_BIN", v); }
    let (artifact, _, _) = res.expect("compile freestanding host binary failed");
    assert!(artifact.binary.len() < 65_536, "binary too large: {}", artifact.binary.len());
    let bin_path = tmp.join("standalone_bin");
    std::fs::write(&bin_path, &artifact.binary).unwrap();
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        let _ = std::fs::set_permissions(&bin_path, std::fs::Permissions::from_mode(0o755));
    }
    let status = std::process::Command::new(&bin_path).status().expect("run standalone bin failed");
    let _ = std::fs::remove_dir_all(&tmp);
    assert_eq!(status.code(), Some(77));
}

#[test]
fn v07_cross_compile_all_targets_standalone() {
    let tmp = std::env::temp_dir().join(format!("helo_v07_t2_{}", std::process::id()));
    let _ = std::fs::create_dir_all(&tmp);
    let src_rt = "#[capabilities(fs)]\nfn main() -> i64 {\n    let p = \"t2.txt\";\n    let ok = fs::write(p, \"77\");\n    if ok { 77 } else { 0 }\n}\n";
    std::fs::write(tmp.join("main.hl"), src_rt).unwrap();
    let old = std::env::var("HELO_HOST_BIN").ok();
    std::env::remove_var("HELO_HOST_BIN");
    let (a_lx64, _, _) = compile_project(&tmp, Target::LinuxX64).expect("cross linux-x64 failed");
    let (a_larm, _, _) = compile_project(&tmp, Target::LinuxArm64).expect("cross linux-arm64 failed");
    assert!(a_lx64.binary.len() < 65_536 && a_larm.binary.len() < 65_536);

    let src_pure = "fn main() -> i64 { 42 }\n";
    std::fs::write(tmp.join("main.hl"), src_pure).unwrap();
    let (a_marm, _, _) = compile_project(&tmp, Target::MacosArm64).expect("cross macos-arm64 failed");
    let (a_mx64, _, _) = compile_project(&tmp, Target::MacosX64).expect("cross macos-x64 failed");
    let (a_win, _, _) = compile_project(&tmp, Target::WindowsX64).expect("cross windows-x64 failed");
    if let Some(v) = old { std::env::set_var("HELO_HOST_BIN", v); }
    let _ = std::fs::remove_dir_all(&tmp);
    assert!(a_marm.binary.len() > 100 && a_mx64.binary.len() > 100 && a_win.binary.len() > 100);
}

#[test]
fn v07_dwarf_debug_line_and_symtab_emission() {
    let tmp = std::env::temp_dir().join(format!("helo_v07_t3_{}", std::process::id()));
    let _ = std::fs::create_dir_all(&tmp);
    let src = "fn helper_alpha() -> i64 { 42 }\nfn main() -> i64 { helper_alpha() }\n";
    std::fs::write(tmp.join("main.hl"), src).unwrap();
    let (artifact, _, _) = compile_project_with_opts(&tmp, Target::LinuxX64, true).expect("compile debug failed");
    let bin = &artifact.binary;
    let shnum = u16::from_le_bytes([bin[60], bin[61]]);
    assert!(shnum >= 5, "expected e_shnum >= 5, got {shnum}");
    let bin_str = String::from_utf8_lossy(bin);
    assert!(bin_str.contains(".symtab"), "missing .symtab");
    assert!(bin_str.contains(".strtab"), "missing .strtab");
    assert!(bin_str.contains(".debug_line"), "missing .debug_line");
    assert!(bin_str.contains("helper_alpha"), "missing helper_alpha symbol");

    let (host_art, _, _) = compile_project_with_opts(&tmp, Target::host(), true).expect("compile host debug failed");
    let bin_path = tmp.join("debug_bin");
    std::fs::write(&bin_path, &host_art.binary).unwrap();
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        let _ = std::fs::set_permissions(&bin_path, std::fs::Permissions::from_mode(0o755));
    }
    let status = std::process::Command::new(&bin_path).status().expect("run debug bin failed");
    let _ = std::fs::remove_dir_all(&tmp);
    assert_eq!(status.code(), Some(42));
}

#[test]
fn v07_formatter_idempotence_and_semantics() {
    let unformatted = "// Module header\n#[capabilities(fs)]\npub port Runner { fn run(&mut self) -> i64; }\nstruct State { count: i64, }\nfn compute(x: i64) -> i64\n    requires x > 0\n    ensures result > 1 {\n    x + 1\n}\n";
    let formatted = format_source(unformatted).expect("format unformatted failed");
    assert!(formatted.contains("// Module header"));
    assert!(formatted.contains("#[capabilities(fs)]"));
    assert!(formatted.contains("pub port Runner"));
    assert!(formatted.contains("requires x > 0"));
    let second = format_source(&formatted).expect("format idempotence failed");
    assert_eq!(formatted, second, "formatter is not idempotent");

    let showcase_path = Path::new("examples/showcase.hl");
    if showcase_path.exists() {
        let showcase = std::fs::read_to_string(showcase_path).unwrap();
        let f_showcase = format_source(&showcase).expect("showcase format failed");
        let f2_showcase = format_source(&f_showcase).expect("showcase re-format failed");
        assert_eq!(f_showcase, f2_showcase);
        check_source(&f_showcase).expect("formatted showcase failed check_source");
    }
}

#[test]
fn v07_lsp_framed_end_to_end_session() {
    let mut framed = Vec::new();
    write_lsp_message(&mut framed, "{\"test\":true}").unwrap();
    let mut cur = std::io::Cursor::new(framed);
    let read_back = read_lsp_message(&mut cur).unwrap().unwrap();
    assert_eq!(read_back, "{\"test\":true}");

    let mut session = LspSession::new();
    let r_init = session.handle_message("{\"jsonrpc\":\"2.0\",\"id\":1,\"method\":\"initialize\",\"params\":{}}");
    assert!(r_init.iter().any(|m| m.contains("capabilities")));

    let broken_src = "struct Acc { val: i64 }\nfn broken() {\n    let a = Acc { val: 1 };\n    let b = a;\n    let c = a;\n}\n";
    let r_open = session.handle_message(&format!("{{\"jsonrpc\":\"2.0\",\"method\":\"textDocument/didOpen\",\"params\":{{\"textDocument\":{{\"uri\":\"file:///test.hl\",\"text\":\"{}\"}}}}}}", broken_src.replace('\n', "\\n")));
    assert!(r_open.iter().any(|m| m.contains("E0382")));

    let valid_src = "fn calc(x: i64) -> i64 requires x > 0 { x + 1 }\n";
    let r_change = session.handle_message(&format!("{{\"jsonrpc\":\"2.0\",\"method\":\"textDocument/didChange\",\"params\":{{\"textDocument\":{{\"uri\":\"file:///test.hl\"}},\"contentChanges\":[{{\"text\":\"{}\"}}]}}}}", valid_src.replace('\n', "\\n")));
    assert!(r_change.iter().any(|m| m.contains("\"diagnostics\":[]")));

    let r_hov = session.handle_message("{\"jsonrpc\":\"2.0\",\"id\":2,\"method\":\"textDocument/hover\",\"params\":{\"textDocument\":{\"uri\":\"file:///test.hl\"},\"position\":{\"line\":0,\"character\":3}}}");
    assert!(r_hov.iter().any(|m| m.contains("calc")));

    let r_def = session.handle_message("{\"jsonrpc\":\"2.0\",\"id\":3,\"method\":\"textDocument/definition\",\"params\":{\"textDocument\":{\"uri\":\"file:///test.hl\"},\"position\":{\"line\":0,\"character\":3}}}");
    assert!(r_def.iter().any(|m| m.contains("file:///test.hl")));

    let r_fmt = session.handle_message("{\"jsonrpc\":\"2.0\",\"id\":4,\"method\":\"textDocument/formatting\",\"params\":{\"textDocument\":{\"uri\":\"file:///test.hl\"},\"options\":{}}}");
    assert!(r_fmt.iter().any(|m| m.contains("newText")));

    let r_shut = session.handle_message("{\"jsonrpc\":\"2.0\",\"id\":5,\"method\":\"shutdown\"}");
    assert!(r_shut.iter().any(|m| m.contains("\"result\":null")));
    session.handle_message("{\"jsonrpc\":\"2.0\",\"method\":\"exit\"}");
    assert!(session.should_exit());
}
