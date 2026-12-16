// SPDX-License-Identifier: Apache-2.0

use std::fs;
use std::path::{Path, PathBuf};
use std::sync::Mutex;

use helonium::rt::plugin_capsule::{decode_and_verify_hplug, host_arch_id};
use helonium::{build_plugin_capsule, run_project_jit};

static P1_LOCK: Mutex<()> = Mutex::new(());

fn p1_tmp(tag: &str) -> PathBuf {
    let p = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("target/helo_v16_p1_tmp")
        .join(format!("{}_{}", tag, std::process::id()));
    let _ = fs::remove_dir_all(&p);
    fs::create_dir_all(&p).unwrap();
    p
}

fn write_host_port_app(dir: &Path, port_src: &str, main_src: &str) {
    let _ = fs::create_dir_all(dir.join("src/ports"));
    let _ = fs::create_dir_all(dir.join("src/adapters"));
    fs::write(
        dir.join("codernic-manifest.json"),
        r#"{"schema":"https://codernic.dev/schemas/manifest-v2.json","name":"p1_app","version":"0.4.0","package_type":"application"}"#,
    ).unwrap();
    fs::write(dir.join("src/ports/tool.hl"), port_src).unwrap();
    fs::write(
        dir.join("src/adapters/tool.hl"),
        "use ports::tool::ToolPort;\npub struct LocalTool {}\nimpl ToolPort for LocalTool {\n    pub fn run(&self, x: i64) -> i64 { x }\n}\n",
    ).unwrap();
    fs::write(dir.join("src/main.hl"), main_src).unwrap();
}

#[test]
fn p1_hplug_zero_copy_bytes_abi() {
    let _g = P1_LOCK.lock().unwrap_or_else(|e| e.into_inner());
    let dir = p1_tmp("bytes_abi");
    let port = "pub port ToolPort { fn run(&self, x: i64) -> i64; }\n";
    let plug_src = r#"#[capabilities(pure)]
fn main() -> i64 {
    let m = plugin::method();
    if m == "shift" {
        let inp = plugin::input_bytes();
        let mut out = Bytes::with_capacity(inp.len());
        let mut i = 0;
        while i < inp.len() {
            out.push(inp.get(i) + 1);
            i += 1;
        }
        plugin::ret_bytes(out);
        return 0;
    }
    1
}
"#;
    let plug_hl = dir.join("plug.hl");
    fs::write(&plug_hl, plug_src).unwrap();
    let cap_path = dir.join("shift.hplug");
    let cap_str = cap_path.to_string_lossy().replace('\\', "/");
    let main_src = format!(
        "use adapters::tool::LocalTool;\nuse ports::tool::ToolPort;\nfn main() {{\n    let _t = LocalTool {{}};\n    let plug = Plugin::<ToolPort>::load(\"{cap_str}\");\n    let src = Bytes::from_str(\"abc\");\n    let out = plug.call_bytes(\"shift\", &src);\n    assert_eq(out.to_utf8(), \"bcd\");\n    assert_eq(src.to_utf8(), \"abc\");\n}}\n"
    );
    write_host_port_app(&dir, port, &main_src);
    let (hplug_bytes, _) = build_plugin_capsule(&plug_hl, Some(&dir), Some("ToolPort")).expect("build hplug");
    fs::write(&cap_path, &hplug_bytes).unwrap();
    let (_, code) = run_project_jit(&dir, vec![]).expect("run failed");
    assert_eq!(code, 0);
    let _ = fs::remove_dir_all(&dir);
}

#[test]
fn p1_hplug_bounded_infinite_loop_out_of_fuel() {
    let _g = P1_LOCK.lock().unwrap_or_else(|e| e.into_inner());
    let dir = p1_tmp("fuel_trap");
    let port = "pub port ToolPort { fn run(&self, x: i64) -> i64; }\n";
    let plug_src = r#"#[capabilities(pure)]
fn main() -> i64 {
    let mut i = 0;
    while true {
        i += 1;
    }
    i
}
"#;
    let plug_hl = dir.join("spin.hl");
    fs::write(&plug_hl, plug_src).unwrap();
    let cap_path = dir.join("spin.hplug");
    let cap_str = cap_path.to_string_lossy().replace('\\', "/");
    let main_src = format!(
        "use adapters::tool::LocalTool;\nuse ports::tool::ToolPort;\nfn main() {{\n    let _t = LocalTool {{}};\n    let plug = Plugin::<ToolPort>::load(\"{cap_str}\");\n    let inp = Bytes::new();\n    let out = plug.call_bounded(\"spin\", &inp, 250, 65536);\n    assert_eq(out.len(), 0);\n    assert_eq(plug.last_trap().contains(\"OutOfFuel\"), true);\n}}\n"
    );
    write_host_port_app(&dir, port, &main_src);
    let (hplug_bytes, _) = build_plugin_capsule(&plug_hl, Some(&dir), Some("ToolPort")).expect("build spin");
    fs::write(&cap_path, &hplug_bytes).unwrap();
    let (_, code) = run_project_jit(&dir, vec![]).expect("run failed");
    assert_eq!(code, 0);
    let _ = fs::remove_dir_all(&dir);
}

#[test]
fn p1_hplug_bounded_oom_memory_cap() {
    let _g = P1_LOCK.lock().unwrap_or_else(|e| e.into_inner());
    let dir = p1_tmp("oom_trap");
    let port = "pub port ToolPort { fn run(&self, x: i64) -> i64; }\n";
    let plug_src = r#"#[capabilities(pure)]
fn main() -> i64 {
    let big = Bytes::with_capacity(1048576);
    plugin::ret_bytes(big);
    0
}
"#;
    let plug_hl = dir.join("oom.hl");
    fs::write(&plug_hl, plug_src).unwrap();
    let cap_path = dir.join("oom.hplug");
    let cap_str = cap_path.to_string_lossy().replace('\\', "/");
    let main_src = format!(
        "use adapters::tool::LocalTool;\nuse ports::tool::ToolPort;\nfn main() {{\n    let _t = LocalTool {{}};\n    let plug = Plugin::<ToolPort>::load(\"{cap_str}\");\n    let inp = Bytes::new();\n    let out = plug.call_bounded(\"oom\", &inp, 50000, 4096);\n    assert_eq(out.len(), 0);\n    assert_eq(plug.last_trap().contains(\"OutOfMemory\"), true);\n}}\n"
    );
    write_host_port_app(&dir, port, &main_src);
    let (hplug_bytes, _) = build_plugin_capsule(&plug_hl, Some(&dir), Some("ToolPort")).expect("build oom");
    fs::write(&cap_path, &hplug_bytes).unwrap();
    let (_, code) = run_project_jit(&dir, vec![]).expect("run failed");
    assert_eq!(code, 0);
    let _ = fs::remove_dir_all(&dir);
}

#[test]
fn p1_pure_plugin_strict_isolation_and_header_integrity() {
    let _g = P1_LOCK.lock().unwrap_or_else(|e| e.into_inner());
    let dir = p1_tmp("isolation");
    let env_plug = dir.join("env_plug.hl");
    fs::write(&env_plug, "#[capabilities(pure)]\nfn main() -> i64 { let _ = cli::env_or(\"PATH\", \"\"); 0 }\n").unwrap();
    assert!(build_plugin_capsule(&env_plug, None, None).is_err(), "pure plugin must not read host env");

    let ok_plug = dir.join("ok_plug.hl");
    fs::write(&ok_plug, "#[capabilities(pure)]\nfn main() -> i64 { plugin::arg0() * 3 }\n").unwrap();
    let (bytes, _) = build_plugin_capsule(&ok_plug, None, None).expect("build ok_plug");
    assert!(decode_and_verify_hplug(&bytes, None).is_ok());

    let mut tamper_caps = bytes.clone();
    tamper_caps[12] ^= 0x01;
    assert!(decode_and_verify_hplug(&tamper_caps, None).is_err(), "tampered cap_mask must fail");

    let mut tamper_arch = bytes.clone();
    tamper_arch[8] = if host_arch_id() == 1 { 2 } else { 1 };
    assert!(decode_and_verify_hplug(&tamper_arch, None).is_err(), "wrong arch_id must fail");

    let h = helonium::rt::bytes_store::alloc_bytes(b"host_secret".to_vec());
    let _guard = helonium::rt::plugin_sandbox::SandboxGuard::enter(0, 1000, 4096, "test".into(), 0, 0, 0);
    assert!(helonium::rt::bytes_store::with_bytes_buf(h, |b| b.len()).is_none(), "pure sandbox must not read host Bytes handle");
    assert!(!helonium::rt::ops::is_op_allowed_by_mask(helonium::rt::RtOp::PluginLoad as u32, 0));
    let _ = fs::remove_dir_all(&dir);
}
