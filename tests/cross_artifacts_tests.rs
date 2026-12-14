// SPDX-License-Identifier: Apache-2.0

use std::fs;
use helonium::codegen::Target;
#[cfg(target_os = "linux")]
use helonium::rt::gpu::dynlib::DynLib;
use helonium::{compile_project_shared_lib, compile_project_with_opts};

#[test]
fn p4_freestanding_cross_compile_and_macos_universal_fat() {
    let dir = std::env::temp_dir().join(format!("helo_p4_cross_{}", std::process::id()));
    let _ = fs::remove_dir_all(&dir);
    fs::create_dir_all(dir.join("src")).expect("mkdir");
    let src = concat!(
        "#[capabilities(pure)]\n",
        "fn main() -> i64 {\n",
        "    let a = \"helo\";\n",
        "    let b = \"world\";\n",
        "    let c = a + b;\n",
        "    if c == \"heloworld\" { 0 } else { 1 }\n",
        "}\n",
    );
    fs::write(dir.join("src/main.hl"), src).expect("write");

    let elf_x64 = compile_project_with_opts(&dir, Target::LinuxX64, false).expect("linux-x64").0.binary;
    assert_eq!(&elf_x64[0..4], b"\x7fELF");
    let elf_a64 = compile_project_with_opts(&dir, Target::LinuxArm64, false).expect("linux-arm64").0.binary;
    assert_eq!(&elf_a64[0..4], b"\x7fELF");
    let mac_a64 = compile_project_with_opts(&dir, Target::MacosArm64, false).expect("macos-arm64").0.binary;
    assert_eq!(u32::from_le_bytes(mac_a64[0..4].try_into().unwrap()), 0xFEED_FACF);
    let mac_x64 = compile_project_with_opts(&dir, Target::MacosX64, false).expect("macos-x64").0.binary;
    assert_eq!(u32::from_le_bytes(mac_x64[0..4].try_into().unwrap()), 0xFEED_FACF);
    let win_x64 = compile_project_with_opts(&dir, Target::WindowsX64, false).expect("windows-x64").0.binary;
    assert_eq!(&win_x64[0..2], b"MZ");

    let fat = compile_project_with_opts(&dir, Target::MacosUniversal, false).expect("macos-universal").0.binary;
    assert_eq!(u32::from_be_bytes(fat[0..4].try_into().unwrap()), 0xCAFE_BABE);
    assert_eq!(u32::from_be_bytes(fat[4..8].try_into().unwrap()), 2);
    let off0 = u32::from_be_bytes(fat[16..20].try_into().unwrap());
    let off1 = u32::from_be_bytes(fat[36..40].try_into().unwrap());
    assert_eq!(off0 % 0x4000, 0);
    assert_eq!(off1 % 0x4000, 0);
    let _ = fs::remove_dir_all(&dir);
}

#[test]
fn p4_cdylib_shared_library_emission_and_dlopen_invoke() {
    let dir = std::env::temp_dir().join(format!("helo_p4_so_{}", std::process::id()));
    let _ = fs::remove_dir_all(&dir);
    fs::create_dir_all(dir.join("src")).expect("mkdir");
    let src = concat!(
        "#[capabilities(pure)]\n",
        "#[export]\n",
        "pub fn add_nums(a: i64, b: i64) -> i64 { a + b }\n",
        "fn main() -> i64 { 0 }\n",
    );
    fs::write(dir.join("src/main.hl"), src).expect("write");

    let dylib = compile_project_shared_lib(&dir, Target::MacosUniversal).expect("macos universal dylib").0.binary;
    assert_eq!(u32::from_be_bytes(dylib[0..4].try_into().unwrap()), 0xCAFE_BABE);
    let dll = compile_project_shared_lib(&dir, Target::WindowsX64).expect("win dll").0.binary;
    assert_eq!(&dll[0..2], b"MZ");

    let host = Target::host();
    let so_bytes = compile_project_shared_lib(&dir, host).expect("host cdylib").0.binary;
    assert!(!so_bytes.is_empty(), "host cdylib must not be empty");
    #[cfg(target_os = "linux")]
    {
        assert_eq!(&so_bytes[0..4], b"\x7fELF");
        assert_eq!(u16::from_le_bytes(so_bytes[16..18].try_into().unwrap()), 3); // ET_DYN
        let so_path = dir.join("libmath.so");
        fs::write(&so_path, &so_bytes).expect("write .so");
        let lib = DynLib::open_any(&[so_path.to_str().unwrap()]).expect("dlopen emitted .so");
        assert_eq!(lib.call("add_nums", &[19, 23]).expect("call add_nums"), 42);
    }
    let _ = fs::remove_dir_all(&dir);
}
