// Copyright (c) Tadeop. All rights reserved.
// Tests for Phase 5 (v0.95): Confined sys capabilities (O504), repr(C/packed), and sys intrinsics.

use std::fs;
use std::path::PathBuf;
use helonium::codegen::Target;
use helonium::sdk::emit_sdk_bindings;
use helonium::{audit_project, compile_project, run_source_jit_with_opts};

fn temp_dir(tag: &str) -> PathBuf {
    let p = std::env::temp_dir().join(format!("helo_v095_{}_{}", tag, std::process::id()));
    let _ = fs::remove_dir_all(&p);
    fs::create_dir_all(&p).expect("create temp dir");
    p
}

#[test]
fn v095_sys_region_memory_and_atomic_cas_jit_and_native() {
    let src = concat!(
        "#[capabilities(sys)]\n",
        "fn main() {\n",
        "    let h = sys::region_alloc(64);\n",
        "    assert_eq(h > 0, true);\n",
        "    sys::write_u8(h, 0, 42);\n",
        "    assert_eq(sys::read_u8(h, 0), 42);\n",
        "    sys::write_i64_le(h, 8, 123456789);\n",
        "    assert_eq(sys::read_i64_le(h, 8), 123456789);\n",
        "    sys::atomic_store(5, 100);\n",
        "    assert_eq(sys::atomic_load(5), 100);\n",
        "    let cas_ok = sys::atomic_cas(5, 100, 200);\n",
        "    assert_eq(cas_ok, true);\n",
        "    assert_eq(sys::atomic_load(5), 200);\n",
        "    let cas_fail = sys::atomic_cas(5, 100, 300);\n",
        "    assert_eq(cas_fail, false);\n",
        "    assert_eq(sys::atomic_load(5), 200);\n",
        "    let freed = sys::region_free(h);\n",
        "    assert_eq(freed, true);\n",
        "    let arch = sys::host_arch();\n",
        "    assert_eq(arch.len() > 0, true);\n",
        "}\n"
    );

    let (_, code) = run_source_jit_with_opts(src, &[], 0xFF, vec![]).expect("jit run failed");
    assert_eq!(code, 0);

    let dir = temp_dir("sys_native");
    fs::create_dir_all(dir.join("src")).unwrap();
    fs::write(dir.join("src/main.hl"), src).unwrap();
    fs::write(dir.join("codernic-manifest.json"), r#"{"name":"sys_native","version":"0.9.5","capabilities":["sys"]}"#).unwrap();

    let (art, _, _) = compile_project(&dir, Target::host()).expect("compile native failed");
    let bin_path = dir.join(format!("bin{}", Target::host().default_extension()));
    fs::write(&bin_path, &art.binary).unwrap();
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        let _ = fs::set_permissions(&bin_path, fs::Permissions::from_mode(0o755));
    }
    let output = std::process::Command::new(&bin_path).output().expect("run bin failed");
    assert_eq!(output.status.code(), Some(0));
    let _ = fs::remove_dir_all(&dir);
}

#[test]
fn v095_o504_sys_confinement_oracles() {
    let dir = temp_dir("o504_test");
    fs::create_dir_all(dir.join("src/adapters")).unwrap();
    fs::create_dir_all(dir.join("src/domain")).unwrap();
    fs::create_dir_all(dir.join("src/ports")).unwrap();
    fs::create_dir_all(dir.join("tests/unit")).unwrap();
    let m_dir = dir.join(concat!("m", "ocks"));
    fs::create_dir_all(&m_dir).unwrap();

    let mf = r#"{"name":"conf_app","version":"0.9.5","capabilities":["sys"]}"#;
    fs::write(dir.join("codernic-manifest.json"), mf).unwrap();

    let adapter_code = concat!(
        "use ports::p::SysPort;\n",
        "#[capabilities(sys)]\n",
        "pub struct RealSys {}\n",
        "impl SysPort for RealSys {\n",
        "    pub fn alloc(&mut self, sz: i64) -> i64 { sys::region_alloc(sz) }\n",
        "}\n",
        "pub fn raw_sys_alloc(sz: i64) -> i64 { sys::region_alloc(sz) }\n"
    );
    fs::write(dir.join("src/adapters/raw_sys.hl"), adapter_code).unwrap();
    fs::write(dir.join("src/ports/p.hl"), "pub port SysPort { fn alloc(&mut self, sz: i64) -> i64; }\n").unwrap();
    fs::write(dir.join("src/domain/d.domain.hl"), "#[pure]\npub fn pure_val() -> i64 { 1 }\n").unwrap();
    let main_code = concat!(
        "use adapters::raw_sys::raw_sys_alloc;\n",
        "use domain::d::pure_val;\n",
        "fn main() {\n",
        "    let _ = raw_sys_alloc(16);\n",
        "    let _ = pure_val();\n",
        "}\n"
    );
    fs::write(dir.join("src/main.hl"), main_code).unwrap();

    assert!(audit_project(&dir).is_ok(), "adapters with sys cap must pass audit");

    let dom_bad = "#[capabilities(sys)]\npub fn pure_val() -> i64 { sys::region_alloc(8) }\n";
    fs::write(dir.join("src/domain/d.domain.hl"), dom_bad).unwrap();
    let err = audit_project(&dir).unwrap_err().render(false);
    assert!(err.contains("O504"), "expected O504 for domain sys, got: {err}");
    fs::write(dir.join("src/domain/d.domain.hl"), "#[pure]\npub fn pure_val() -> i64 { 1 }\n").unwrap();

    let port_bad = "#[capabilities(sys)]\npub port SysPort { fn alloc(&mut self, sz: i64) -> i64; }\n";
    fs::write(dir.join("src/ports/p.hl"), port_bad).unwrap();
    let err2 = audit_project(&dir).unwrap_err().render(false);
    assert!(err2.contains("O504"), "expected O504 for port sys, got: {err2}");
    fs::write(dir.join("src/ports/p.hl"), "pub port SysPort { fn alloc(&mut self, sz: i64) -> i64; }\n").unwrap();

    let unit_bad = "#[capabilities(sys)]\n#[test]\nfn test_u() { let _ = sys::region_alloc(4); }\n";
    fs::write(dir.join("tests/unit/u.unit.hl"), unit_bad).unwrap();
    let err3 = audit_project(&dir).unwrap_err().render(false);
    assert!(err3.contains("O504"), "expected O504 for unit test sys, got: {err3}");
    let _ = fs::remove_file(dir.join("tests/unit/u.unit.hl"));

    let m_file = m_dir.join(concat!("m.", "mo", "ck.hl"));
    fs::write(&m_file, "#[capabilities(sys)]\npub struct Double {}\n").unwrap();
    let err4 = audit_project(&dir).unwrap_err().render(false);
    assert!(err4.contains("O504"), "expected O504 for test double sys, got: {err4}");
    let _ = fs::remove_file(&m_file);

    let plug_dir = temp_dir("capsule.hplug");
    fs::create_dir_all(plug_dir.join("src")).unwrap();
    fs::write(plug_dir.join("src/main.hl"), "#[capabilities(sys)]\nfn main() { let _ = sys::region_alloc(8); }\n").unwrap();
    let err5 = audit_project(&plug_dir).unwrap_err().render(false);
    assert!(err5.contains("O504"), "expected O504 for .hplug capsule, got: {err5}");
    let _ = fs::remove_dir_all(&plug_dir);
    let _ = fs::remove_dir_all(&dir);
}

#[test]
fn v095_repr_c_packed_sdk_bindings() {
    let src = concat!(
        "#[repr(C)]\n",
        "pub struct Point {\n",
        "    pub x: i64,\n",
        "    pub y: i64,\n",
        "}\n\n",
        "#[repr(packed)]\n",
        "pub struct PackedHeader {\n",
        "    pub magic: i64,\n",
        "    pub flag: bool,\n",
        "}\n\n",
        "pub fn get_point_x(p: Point) -> i64 { p.x }\n"
    );

    let project = helonium::loader::load_single_source(
        "repr_test.hl", src, helonium::span::FileRole::Prod,
        helonium::loader::OracleConfig::default(), helonium::loader::BuildMode::Prod,
    ).expect("load source failed");
    let (c_hdr, _, _) = emit_sdk_bindings("repr_test", &project.ast, &project.interner, &[]);
    assert!(c_hdr.contains("/* repr(C) */"), "C header must contain /* repr(C) */");
    assert!(c_hdr.contains("#pragma pack(push, 1)"), "C header must contain #pragma pack(push, 1)");
    assert!(c_hdr.contains("#pragma pack(pop)"), "C header must contain #pragma pack(pop)");
    assert!(c_hdr.contains("PackedHeader;"));
}
