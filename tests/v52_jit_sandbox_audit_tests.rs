// SPDX-License-Identifier: Apache-2.0

use std::fs;
use std::path::PathBuf;

use helonium::blake3::hash_bytes;
use helonium::codegen::jit::pages::host_page_size;
use helonium::codegen::jit::verify_and_map_hplug;
use helonium::rt::plugin_capsule::{encode_hplug_signed, host_arch_id, PluginCapsule};
use helonium::rt::plugin_sandbox::SandboxGuard;
use helonium::rt::sys_mmap::{close_region, mmap_ro, region_slice_pair};
use helonium::rt::trap_jmp::{call_jit_fn0_trapped, trap_longjmp};
use helonium::sys_limits::{read_process_rss_bytes, SystemBudget};

#[test]
fn jit_rejects_fat64_macho_headers_and_preserves_provenance() {
    let seed = [0x61u8; 32];
    for magic in [
        [0xca, 0xfe, 0xba, 0xbf],
        [0xbe, 0xba, 0xfe, 0xca],
        [0xbf, 0xba, 0xfe, 0xca],
    ] {
        let mut bad = vec![0u8; 64];
        bad[0..4].copy_from_slice(&magic);
        bad[24..32].copy_from_slice(&40u64.to_le_bytes());
        let cap = PluginCapsule { arch_id: host_arch_id(), cap_mask: 0, abi_hash: [0x62u8; 32], blob: bad };
        let signed = encode_hplug_signed(&cap, &seed);
        let err = verify_and_map_hplug(&signed, Some(&[0x62u8; 32]))
            .err()
            .expect("64-bit fat Mach-O header must be rejected");
        assert!(err.contains("cannot be mapped as native JIT"), "got: {err}");
    }

    let mut blob = vec![0u8; 64];
    blob[24..32].copy_from_slice(&40u64.to_le_bytes());
    #[cfg(target_arch = "x86_64")]
    blob[40..46].copy_from_slice(&[0xb8, 9, 0, 0, 0, 0xc3]);
    #[cfg(target_arch = "aarch64")]
    blob[40..48].copy_from_slice(&[0x20, 0x01, 0x80, 0xd2, 0xc0, 0x03, 0x5f, 0xd6]);

    let cap = PluginCapsule { arch_id: host_arch_id(), cap_mask: 0, abi_hash: [0x62u8; 32], blob: blob.clone() };
    let mapped = verify_and_map_hplug(&encode_hplug_signed(&cap, &seed), Some(&[0x62u8; 32])).unwrap();
    assert!(mapped.verify_provenance(&hash_bytes(&blob)));
    #[cfg(any(target_arch = "x86_64", target_arch = "aarch64"))]
    assert_eq!(mapped.execute(), 9);
}

#[test]
fn sys_limits_rss_and_page_size_are_consistent() {
    let ps = host_page_size();
    assert!(ps >= 4096 && ps.is_power_of_two(), "invalid host page size: {ps}");
    let budget = SystemBudget::for_host();
    assert!(budget.cpu_cores >= 1 && budget.total_mem_bytes >= 1024 * 1024);
    let rss = read_process_rss_bytes();
    assert!(rss > 0, "RSS must be non-zero on host");
    #[cfg(target_os = "linux")]
    assert_eq!(rss % (ps as u64), 0, "Linux RSS must be page-size aligned");
}

#[test]
fn sys_mmap_ro_rejects_empty_and_cleans_up_valid_file() {
    assert_eq!(mmap_ro("/nonexistent_helo_v52_path_missing"), 0);
    let dir: PathBuf = std::env::temp_dir().join(format!("helo_v52_mmap_{}", std::process::id()));
    fs::create_dir_all(&dir).unwrap();
    let empty = dir.join("empty.bin");
    fs::write(&empty, b"").unwrap();
    assert_eq!(mmap_ro(empty.to_str().unwrap()), 0);

    let data_path = dir.join("data.bin");
    fs::write(&data_path, b"helonium_mmap_ok").unwrap();
    #[cfg(unix)]
    {
        let h = mmap_ro(data_path.to_str().unwrap());
        assert!(h > 0, "expected valid mmap handle");
        let (ptr, len) = region_slice_pair(h);
        assert!(ptr != 0 && len == 16);
        assert!(close_region(h, false));
        assert_eq!(region_slice_pair(h), (0, 0));
        assert!(!close_region(h, false));
    }
    #[cfg(not(unix))]
    {
        assert_eq!(mmap_ro(data_path.to_str().unwrap()), 0);
        assert_eq!(region_slice_pair(1), (0, 0));
    }
    let _ = fs::remove_dir_all(&dir);
}

#[test]
fn trap_jmp_nested_guards_restore_outer_jump_target() {
    extern "C" fn inner_trap() -> i64 {
        trap_longjmp();
        11
    }
    extern "C" fn outer_calls_inner_then_traps() -> i64 {
        let inner: extern "C" fn() -> i64 = inner_trap;
        let rc = call_jit_fn0_trapped(inner as usize);
        if rc == i32::MIN {
            trap_longjmp();
        }
        99
    }
    let guard = SandboxGuard::enter(0, 1000, 65_536, "nested_trap".into(), 0, 0, 0);
    let outer: extern "C" fn() -> i64 = outer_calls_inner_then_traps;
    assert_eq!(call_jit_fn0_trapped(outer as usize), i32::MIN);
    assert_eq!(call_jit_fn0_trapped(0), -1);
    let _ = guard.finish();
}
