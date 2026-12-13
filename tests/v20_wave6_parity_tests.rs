// SPDX-License-Identifier: Apache-2.0

use std::process::Command;

use helonium::rt::simd_fast::compute_row_range_fast;
use helonium::rt::simd_par::ternary_matvec_slice_cpu;
use helonium::run_source_jit;

#[test]
fn wave6_expanded_map_and_set_key_types_jit() {
    let src = r#"
#[derive(Copy)]
enum Role { Admin, Member }

fn main() -> i64 {
    let mut m32: Map<i32, i64> = Map::<i32, i64>::new();
    let k1: i32 = 10;
    let k2: i32 = 20;
    m32.insert(k1, 100);
    m32.insert(k2, 200);
    assert_eq(m32.contains_key(k1), true);
    let got = match m32.get(k2) {
        Option::Some(v) => v,
        Option::None => -1,
    };
    assert_eq(got, 200);

    let mut s8: Set<u8> = Set::<u8>::new();
    let b1: u8 = 7;
    let b2: u8 = 9;
    assert_eq(s8.insert(b1), true);
    assert_eq(s8.insert(b1), false);
    assert_eq(s8.contains(b1), true);
    assert_eq(s8.contains(b2), false);

    let mut mr: Map<Role, i64> = Map::<Role, i64>::new();
    mr.insert(Role::Admin, 999);
    assert_eq(mr.contains_key(Role::Admin), true);
    0
}
"#;
    let (_, code) = run_source_jit(src, vec![]).expect("expanded map/set key JIT");
    assert_eq!(code, 0);
}

#[test]
fn wave6_simd_fast_parity_and_threshold() {
    for (rows, cols) in [(1usize, 16usize), (7, 73), (64, 1024)] {
        let stride = (cols + 3) >> 2;
        let w: Vec<u8> = (0..(rows * stride)).map(|i| ((i * 53 + 0x15) & 0xff) as u8).collect();
        let x: Vec<i8> = (0..cols).map(|i| ((i as i32 * 3 - 20) % 45) as i8).collect();
        let mut fast = vec![0i32; rows];
        let mut par = vec![0i32; rows];
        compute_row_range_fast(&w, &x, &mut fast, 0, cols);
        ternary_matvec_slice_cpu(&w, &x, &mut par, rows, cols, 4);
        assert_eq!(fast, par, "mismatch at {rows}x{cols}");
    }
}

#[test]
fn wave6_cli_bench_loc_json() {
    let bin = env!("CARGO_BIN_EXE_helo");
    let out = Command::new(bin).args(["bench", "loc", "400", "--json"]).output().expect("helo bench loc");
    assert!(out.status.success(), "stderr: {}", String::from_utf8_lossy(&out.stderr));
    let js = String::from_utf8_lossy(&out.stdout);
    assert!(js.contains("\"actual_lines\":") && js.contains("\"lines_per_sec\":"), "js={js}");
}
