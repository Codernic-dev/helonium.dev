// SPDX-License-Identifier: Apache-2.0

use helonium::codegen::Target;
use helonium::compile_project;

#[test]
fn test_v10_os_abi_selfhost_rt_end_to_end() {
    let tmp = std::env::temp_dir().join(format!("helo_v10_{}", std::process::id()));
    let _ = std::fs::create_dir_all(&tmp);
    let out_file = tmp.join("v10_payload.bin");
    let out_path = out_file.to_str().unwrap().replace('\\', "/");

    let src = format!(r#"
#[capabilities(fs)]
fn check_cli() -> str {{
    let argc = cli::arg_count();
    if argc < 2 {{ return ""; }}
    let a1 = cli::arg(1);
    if a1 != "selfhost_dx" {{ return ""; }}
    a1
}}

#[capabilities(fs)]
fn check_vec(a1: str) -> bool {{
    let mut nums: Vec<i64> = Vec::new();
    nums.push(10);
    nums.push(20);
    nums.push(30);
    let p = nums.pop();
    if nums.len() != 2 || p != 30 {{ return false; }}
    nums.set(1, 99);
    if nums.get(0) != 10 || nums.get(1) != 99 {{ return false; }}

    let mut words: Vec<str> = Vec::new();
    words.push("hello");
    words.push(a1);
    if words.len() != 2 || words.get(0) != "hello" || words.get(1) != "selfhost_dx" {{ return false; }}
    true
}}

#[capabilities(fs)]
fn check_bytes(out_path: str) -> bool {{
    let mut b = Bytes::new();
    b.push(72);
    b.push(69);
    b.push(76);
    b.push(80);
    if b.len() != 4 || b.is_empty() || b.get(0) != 72 {{ return false; }}
    let ok_w = fs::write_bytes(out_path, &b);
    if !ok_w {{ return false; }}
    let r = fs::read_bytes(out_path);
    if r.len() != 4 || r.get(3) != 80 || r.to_utf8() != "HELP" {{ return false; }}
    true
}}

#[capabilities(fs)]
fn main() -> i64 {{
    let a1 = check_cli();
    if a1 != "selfhost_dx" {{ return 1; }}
    if !check_vec(a1) {{ return 2; }}
    if !check_bytes("{out_path}") {{ return 3; }}
    77
}}
"#);

    std::fs::write(tmp.join("main.hl"), src).unwrap();
    let old_env = std::env::var("HELO_HOST_BIN").ok();
    std::env::remove_var("HELO_HOST_BIN");
    let res = compile_project(&tmp, Target::host());
    if let Some(v) = old_env { std::env::set_var("HELO_HOST_BIN", v); }
    let (artifact, _, _) = res.expect("compile freestanding host binary failed");
    assert!(artifact.binary.len() < 65_536, "binary too large (host used?): {}", artifact.binary.len());

    let bin_path = tmp.join("standalone_v10_bin");
    std::fs::write(&bin_path, &artifact.binary).unwrap();
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        let _ = std::fs::set_permissions(&bin_path, std::fs::Permissions::from_mode(0o755));
    }

    let status = std::process::Command::new(&bin_path)
        .arg("selfhost_dx")
        .status()
        .expect("run standalone v10 binary failed");

    #[cfg(unix)]
    {
        use std::os::unix::process::ExitStatusExt;
        eprintln!("status: {:?}, signal: {:?}", status, status.signal());
    }
    assert_eq!(status.code(), Some(77), "binary returned unexpected exit code {:?}", status.code());
    let written_bytes = std::fs::read(&out_file).expect("read written binary payload failed");
    let _ = std::fs::remove_dir_all(&tmp);

    assert_eq!(status.code(), Some(77));
    assert_eq!(written_bytes, b"HELP");
}
