// SPDX-License-Identifier: Apache-2.0

mod common;

use std::fs;
use std::path::{Path, PathBuf};
use std::process::Command;

use helonium::codegen::Target;
use helonium::{compile_project, compile_project_with_opts};

fn make_tmp_dir(tag: &str) -> PathBuf {
    let dir = std::env::temp_dir().join(format!(
        "helo_s5_{}_{}_{}",
        tag,
        std::process::id(),
        std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap()
            .as_nanos()
    ));
    fs::create_dir_all(&dir).expect("mkdir tmp");
    dir
}

fn write_sample_project(dir: &Path) {
    let src = "\
fn compute_sum(a: i64, b: i64) -> i64 {
    a * 2 + b
}

fn main() -> i64 {
    let mut v: Vec<i64> = Vec::new();
    v.push(compute_sum(10, 22));
    v.get(0)
}
";
    fs::write(dir.join("main.hl"), src).expect("write main.hl");
}

fn mark_exec(p: &std::path::Path) {
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        let mut perms = fs::metadata(p).unwrap().permissions();
        perms.set_mode(0o755);
        fs::set_permissions(p, perms).unwrap();
    }
    #[cfg(not(unix))]
    {
        assert!(p.exists(), "expected executable artifact at {:?}", p);
    }
}

#[test]
fn s5_freestanding_arm64_linux_and_macos() {
    let tmp = make_tmp_dir("freestanding");
    write_sample_project(&tmp);
    let main_p = tmp.join("main.hl");

    let (elf_art, _, _) = compile_project(&main_p, Target::LinuxArm64).expect("linux-arm64");
    assert_eq!(&elf_art.binary[0..4], b"\x7fELF");
    assert_eq!(u16::from_le_bytes([elf_art.binary[18], elf_art.binary[19]]), 183);
    assert!(elf_art.binary.len() < 131_072);

    let (mac_art, _, _) = compile_project(&main_p, Target::MacosArm64).expect("macos-arm64");
    assert_eq!(u32::from_le_bytes(mac_art.binary[0..4].try_into().unwrap()), 0xfeed_facf);
    assert!(mac_art.binary.len() < 131_072);

    if cfg!(all(target_os = "macos", target_arch = "aarch64")) {
        let exe = tmp.join("sample_mac");
        common::write_executable_atomic(&exe, &mac_art.binary).unwrap();
        let st = common::exec_output_retry(&exe, &[]).expect("run sample_mac");
        assert_eq!(st.status.code(), Some(42));
    }
    let _ = fs::remove_dir_all(&tmp);
}

#[test]
fn s5_selfhost_cross_targets_arm64() {
    let manifest_dir = PathBuf::from(env!("CARGO_MANIFEST_DIR"));
    let selfhost_dir = manifest_dir.join("selfhost");
    let tmp = make_tmp_dir("selfhost_x");
    write_sample_project(&tmp);

    let (s1_art, _, _) = compile_project(&selfhost_dir, Target::host()).expect("s1 compile");
    let s1 = tmp.join("helo_s1");
    common::write_executable_atomic(&s1, &s1_art.binary).unwrap();

    let sample_src = tmp.join("main.hl").to_string_lossy().to_string();
    let lin_out = tmp.join("out_lin_arm64");
    let mac_out = tmp.join("out_mac_arm64");
    let r1 = common::exec_output_retry(
        &s1,
        &["build", &sample_src, "-o", &lin_out.to_string_lossy(), "--target", "linux-arm64"],
    )
    .expect("run s1 linux-arm64");
    assert!(r1.status.success(), "s1 linux-arm64 failed: {:?}", r1);
    let lin_bytes = fs::read(&lin_out).unwrap();
    assert_eq!(&lin_bytes[0..4], b"\x7fELF");
    assert_eq!(u16::from_le_bytes([lin_bytes[18], lin_bytes[19]]), 183);

    let r2 = common::exec_output_retry(
        &s1,
        &["build", &sample_src, "-o", &mac_out.to_string_lossy(), "--target", "macos-arm64"],
    )
    .expect("run s1 macos-arm64");
    assert!(r2.status.success(), "s1 macos-arm64 failed: {:?}", r2);
    let mac_bytes = fs::read(&mac_out).unwrap();
    assert_eq!(u32::from_le_bytes(mac_bytes[0..4].try_into().unwrap()), 0xfeed_facf);
    if cfg!(all(target_os = "macos", target_arch = "aarch64")) {
        mark_exec(&mac_out);
        assert_eq!(common::exec_output_retry(&mac_out, &[]).unwrap().status.code(), Some(42));
    }
    let _ = fs::remove_dir_all(&tmp);
}

#[test]
fn s5_elf_dwarf4_sections_and_symbols() {
    let tmp = make_tmp_dir("elf_dwarf");
    write_sample_project(&tmp);
    let (art, _, _) =
        compile_project_with_opts(&tmp.join("main.hl"), Target::LinuxArm64, true).expect("elf dbg");
    let bin = &art.binary;
    assert_eq!(&bin[0..4], b"\x7fELF");
    assert_eq!(u16::from_le_bytes([bin[60], bin[61]]), 9);
    let raw_str = String::from_utf8_lossy(bin);
    for sect in [".debug_abbrev", ".debug_info", ".debug_line", ".debug_str", ".symtab"] {
        assert!(raw_str.contains(sect), "missing ELF section {sect}");
    }
    assert!(raw_str.contains("compute_sum"), "missing fn symbol in ELF");
    assert!(raw_str.contains("Helonium Compiler"), "missing producer in .debug_str");
    let _ = fs::remove_dir_all(&tmp);
}

#[test]
fn s5_macho_dwarf_symtab_codesign_and_exec() {
    let tmp = make_tmp_dir("macho_dwarf");
    write_sample_project(&tmp);
    let (art, _, _) =
        compile_project_with_opts(&tmp.join("main.hl"), Target::MacosArm64, true).expect("macho dbg");
    let raw_str = String::from_utf8_lossy(&art.binary);
    for marker in ["__DWARF", "__debug_abbrev", "__debug_info", "__debug_line", "__debug_str", "compute_sum"] {
        assert!(raw_str.contains(marker), "missing Mach-O debug marker {marker}");
    }
    if cfg!(all(target_os = "macos", target_arch = "aarch64")) {
        let exe = tmp.join("dbg_mac");
        common::write_executable_atomic(&exe, &art.binary).unwrap();
        assert!(Command::new("codesign").args(["-v"]).arg(&exe).status().unwrap().success());
        let nm_out = String::from_utf8_lossy(&Command::new("nm").arg(&exe).output().unwrap().stdout).into_owned();
        assert!(nm_out.contains("_compute_sum") && nm_out.contains("_main"), "nm missing symbols: {nm_out}");
        let dv_info = String::from_utf8_lossy(
            &Command::new("dwarfdump").arg("--debug-info").arg(&exe).output().unwrap().stdout,
        ).into_owned();
        let dv_ver = String::from_utf8_lossy(
            &Command::new("dwarfdump").arg("--verify").arg(&exe).output().unwrap().stdout,
        ).into_owned();
        assert!(dv_info.contains("DW_TAG_subprogram"), "dwarfdump info: {dv_info}");
        assert!(dv_ver.contains("No errors."), "dwarfdump verify: {dv_ver}");
        assert_eq!(common::exec_output_retry(&exe, &[]).unwrap().status.code(), Some(42));
    }
    let _ = fs::remove_dir_all(&tmp);
}
