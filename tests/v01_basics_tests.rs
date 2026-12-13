// SPDX-License-Identifier: Apache-2.0

mod common;

use helonium::codegen::Target;
use helonium::{check_source, compile_source};

const NLL_STRUCTS_ENUMS_SRC: &str = r#"
#[derive(Copy)]
struct Pair { a: i64, b: i64 }
struct BoxedCounter { val: i64 }
enum Outcome { Value(Pair), Neg(i64), None }

fn add_mut(c: &mut BoxedCounter, d: i64) { c.val += d; }
fn read_val(c: &BoxedCounter) -> i64 { c.val }
fn consume(c: BoxedCounter) -> i64 { c.val }

fn eval_outcome(o: Outcome) -> i64 {
    match o {
        Outcome::Value(p) => p.a * p.b,
        Outcome::Neg(x) => -x,
        Outcome::None => 0,
    }
}

fn main() {
    let mut c = BoxedCounter { val: 10 };
    let r1 = &c;
    let r2 = &c;
    assert_eq(read_val(r1) + read_val(r2), 20);
    add_mut(&mut c, 32);
    let total = consume(c);
    println(total);
    let o1 = Outcome::Value(Pair { a: 6, b: 7 });
    let o2 = Outcome::Neg(15);
    println(eval_outcome(o1));
    println(eval_outcome(o2));
}
"#;

const LOOPS_SC_SRC: &str = r#"
fn main() -> i64 {
    let mut i = 0;
    let mut sum = 0;
    while i < 10 {
        i += 1;
        if i % 2 == 0 { continue; }
        if i > 7 { break; }
        sum += i;
    }
    assert_eq(sum, 16);
    if false && (1 / 0 == 0) { return 99; }
    if true || (1 / 0 == 0) { println(sum); }
    7
}
"#;

fn assert_has_diag(res: Result<(helonium::CompileTimings, helonium::ir::IrModule), Vec<helonium::span::Diagnostic>>, code: &str) {
    let err = match res {
        Err(e) => e,
        Ok(_) => panic!("expected compile error for {}", code),
    };
    assert!(err.iter().any(|d| d.code == code), "missing expected diagnostic {}", code);
}

#[test]
fn native_structs_enums_nll_and_recursion() {
    let (code, stdout) = common::compile_and_run_host("nll_structs_enums", NLL_STRUCTS_ENUMS_SRC);
    assert_eq!(code, 0);
    assert_eq!(stdout, "42\n42\n-15\n");
}

#[test]
fn loops_short_circuit_and_exit_code() {
    let (code, stdout) = common::compile_and_run_host("loops_sc", LOOPS_SC_SRC);
    assert_eq!(code, 7);
    assert_eq!(stdout, "16\n");
}

#[test]
fn borrow_checker_catches_move_and_aliasing_violations() {
    let s_move = "struct Token { id: i64 }\nfn take(t: Token) -> i64 { t.id }\nfn main() { let t = Token { id: 5 }; let _a = take(t); let _b = take(t); }";
    assert_has_diag(check_source(s_move), "E0382");

    let s_alias = "fn clash(a: &mut i64, b: &i64) -> i64 { *a + *b }\nfn main() { let mut x = 1; let _r = clash(&mut x, &x); }";
    assert_has_diag(check_source(s_alias), "E0502");

    let s_mut = "fn main() { let mut x = 10; let a = &mut x; let b = &mut x; *a = 1; *b = 2; }";
    assert_has_diag(check_source(s_mut), "E0499");

    let s_match = "enum Color { Red, Green, Blue }\nfn main() { let c = Color::Red; let _v = match c { Color::Red => 1, Color::Green => 2 }; }";
    assert_has_diag(check_source(s_match), "E0004");
}

#[test]
fn cross_platform_native_containers_valid() {
    let src = "fn main() { println(\"Hello PC, Mac & Linux!\"); }";
    let mac_arm = compile_source(src, Target::MacosArm64).map(|a| a.binary).unwrap_or_default();
    assert_eq!(&mac_arm[0..4], &0xfeed_facfu32.to_le_bytes());

    let mac_x64 = compile_source(src, Target::MacosX64).map(|a| a.binary).unwrap_or_default();
    assert_eq!(&mac_x64[0..4], &0xfeed_facfu32.to_le_bytes());

    let lin_x64 = compile_source(src, Target::LinuxX64).map(|a| a.binary).unwrap_or_default();
    assert_eq!(&lin_x64[0..4], b"\x7fELF");
    assert_eq!(u16::from_le_bytes([lin_x64[18], lin_x64[19]]), 62);

    let lin_arm = compile_source(src, Target::LinuxArm64).map(|a| a.binary).unwrap_or_default();
    assert_eq!(&lin_arm[0..4], b"\x7fELF");
    assert_eq!(u16::from_le_bytes([lin_arm[18], lin_arm[19]]), 183);

    let win_x64 = compile_source(src, Target::WindowsX64).map(|a| a.binary).unwrap_or_default();
    assert_eq!(&win_x64[0..2], b"MZ");
    assert_eq!(&win_x64[0x40..0x44], b"PE\0\0");
    assert_eq!(u16::from_le_bytes([win_x64[0x44], win_x64[0x45]]), 0x8664);
}
