// SPDX-License-Identifier: Apache-2.0

use helonium::coc::{CAP_FFI, CAP_FS};
use helonium::rt::deming::tensor_blas::{dgemm_accel, dgemm_accel_ta, sgemm_f32};
use helonium::rt::ffi::{call_extern_c_i64, read_arg, write_ret};
use helonium::rt::gpu::metal_buf_pool::mps_sgemm_buf;
use helonium::rt::ops_caps::is_op_allowed_by_mask;
use helonium::rt::simd_par::ternary_matvec_par_dispatch;
use helonium::rt::RtOp;

#[test]
fn simd_par_dispatch_rejects_unaligned_overlapping_and_overflowing_ptrs() {
    let w = [0x55u8; 8];
    let x = [1i8, 2, 3, 4];
    let mut out = [99i32; 4];
    let args = [
        w.as_ptr() as u64,
        w.len() as u64,
        x.as_ptr() as u64,
        x.len() as u64,
        out.as_mut_ptr() as u64,
        out.len() as u64,
        2,
        4,
        1,
    ];
    assert_eq!(ternary_matvec_par_dispatch(args.as_ptr() as usize, 0), 0);
    assert_eq!(&out[..2], &[10, 10]);

    let mut unaligned = [7i32; 4];
    let bad_align_args = [
        w.as_ptr() as u64,
        w.len() as u64,
        x.as_ptr() as u64,
        x.len() as u64,
        (unaligned.as_mut_ptr() as u64) + 1,
        3,
        2,
        4,
        1,
    ];
    assert_eq!(ternary_matvec_par_dispatch(bad_align_args.as_ptr() as usize, 0), 0);
    assert_eq!(unaligned, [7i32; 4]);

    let overlap_addr = out.as_mut_ptr() as u64;
    let overlap_args = [
        overlap_addr,
        16,
        x.as_ptr() as u64,
        x.len() as u64,
        overlap_addr,
        4,
        2,
        4,
        1,
    ];
    assert_eq!(ternary_matvec_par_dispatch(overlap_args.as_ptr() as usize, 0), 0);
    assert_eq!(&out[..2], &[10, 10]);

    let oob_args = [
        w.as_ptr() as u64,
        w.len() as u64,
        x.as_ptr() as u64,
        x.len() as u64,
        out.as_mut_ptr() as u64,
        u64::MAX,
        2,
        4,
        1,
    ];
    assert_eq!(ternary_matvec_par_dispatch(oob_args.as_ptr() as usize, 0), 0);
}

#[test]
fn tensor_blas_overwrites_dirty_output_and_guards_invalid_dims() {
    let a = [1.0f32, 2.0, 3.0, 4.0];
    let b = [5.0f32, 6.0, 7.0, 8.0];
    let mut out = [999.0f32; 4];
    sgemm_f32(&a, &b, &mut out, 2, 2, 2, false, false);
    assert_eq!(out, [19.0, 22.0, 43.0, 50.0]);

    sgemm_f32(&a[..2], &b, &mut out, 2, 2, 2, false, false);
    assert_eq!(out, [19.0, 22.0, 43.0, 50.0]);

    let a64 = [1.0f64, 2.0, 3.0, 4.0];
    let b64 = [2.0f64, 0.0, 1.0, 2.0];
    let mut out64 = [777.0f64; 4];
    dgemm_accel(&a64, &b64, &mut out64, 2, 2, 2);
    assert_eq!(out64, [4.0, 4.0, 10.0, 8.0]);

    let mut out64_ta = [555.0f64; 4];
    dgemm_accel_ta(&a64, &b64, &mut out64_ta, 2, 2, 2);
    assert_eq!(out64_ta, [5.0, 6.0, 8.0, 8.0]);

    dgemm_accel(&a64, &b64, &mut out64_ta, 0, 2, 2);
    assert_eq!(out64_ta, [5.0, 6.0, 8.0, 8.0]);
}

#[test]
fn ffi_arg_ret_and_symbol_validation_rejects_bad_inputs() {
    assert_eq!(read_arg(0, 0), 0);
    assert_eq!(read_arg(1, 0), 0);
    assert_eq!(read_arg(usize::MAX - 4, 2), 0);
    write_ret(0, 0, 42);
    write_ret(1, 0, 42);
    write_ret(usize::MAX - 4, 2, 42);

    let mut slots = [0u64; 2];
    write_ret(slots.as_mut_ptr() as usize, 1, 0x1234_5678_9abc_def0);
    assert_eq!(read_arg(slots.as_ptr() as usize, 1), 0x1234_5678_9abc_def0);

    assert!(call_extern_c_i64("", &[]).is_err());
    assert!(call_extern_c_i64("abs\0evil", &[]).is_err());
    assert!(!mps_sgemm_buf(1, usize::MAX / 2, 1, 0, 1, 0, 4, 4, 4, false, false, 1.0, 0.0));
    assert!(!mps_sgemm_buf(1, 0, 1, 0, 1, 0, (u32::MAX as usize) + 1, 4, 4, false, false, 1.0, 0.0));
    assert!(is_op_allowed_by_mask(RtOp::PluginCallIsolated as u32, CAP_FFI));
    assert!(!is_op_allowed_by_mask(RtOp::PluginCallIsolated as u32, CAP_FS));
}

#[cfg(all(target_os = "linux", target_arch = "x86_64"))]
#[test]
fn isolated_worker_attenuates_child_capabilities_to_parent_mask() {
    use helonium::rt::plugin_capsule::{encode_hplug_signed, host_arch_id, PluginCapsule};
    use helonium::rt::plugin_os_sandbox::call_plugin_isolated;
    use helonium::rt::plugin_rt::load_plugin;
    use helonium::rt::plugin_sandbox::{last_trap, SandboxGuard};

    let mut blob = vec![0u8; 64];
    blob[24..32].copy_from_slice(&40u64.to_le_bytes());
    blob[40..58].copy_from_slice(&[
        0x48, 0x8d, 0x05, 0xd1, 0xff, 0xff, 0xff, 0x48, 0x8b, 0x00, 0xbf, 33, 0, 0, 0, 0x31, 0xf6,
        0x31,
    ]);
    blob[58..62].copy_from_slice(&[0xd2, 0xff, 0xe0, 0xc3]);

    let abi = [0x71u8; 32];
    let cap = PluginCapsule { arch_id: host_arch_id(), cap_mask: CAP_FS | CAP_FFI, abi_hash: abi, blob };
    let signed = encode_hplug_signed(&cap, &[0x72u8; 32]);
    let path = std::env::temp_dir().join(format!("helo_v53_cap_{}.hplug", std::process::id()));
    std::fs::write(&path, signed).unwrap();
    let abi_hex: String = abi.iter().map(|b| format!("{b:02x}")).collect();
    let handle = load_plugin(path.to_str().unwrap(), &abi_hex, CAP_FS | CAP_FFI).unwrap();
    let _ = std::fs::remove_file(&path);

    std::env::set_var("HELO_SANDBOX_WORKER_BIN", env!("CARGO_BIN_EXE_helo"));
    let guard = SandboxGuard::enter(CAP_FFI, 100_000, 65_536, "parent".into(), 0, 0, 0);
    let out_h = call_plugin_isolated(handle, "run", 0, 100_000, 65_536);
    let _ = guard.finish();
    assert_eq!(out_h, 0);
    let trap = last_trap();
    assert!(trap.contains("CapDenied: runtime op 33"), "expected CapDenied(33), got: {trap}");
}
