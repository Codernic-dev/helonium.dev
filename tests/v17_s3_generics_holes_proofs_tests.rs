// SPDX-License-Identifier: Apache-2.0

use std::fs;
use std::process::Command;

use helonium::ast::export_source_ast_json;
use helonium::coc::CAP_ALL;
use helonium::fmt::format_ast;
use helonium::ir::Inst;
use helonium::{check_source, run_source_jit_with_opts, verify_source_in_memory, VerifyOptions};

#[test]
fn s3_2_user_generics_struct_enum_fn_impl_monomorphization() {
    let src = concat!(
        "struct Boxed<T> { pub val: T }\n",
        "struct Pair<A, B> { pub a: A, pub b: B }\n",
        "enum MyEither<L, R> { Left(L), Right(R) }\n",
        "impl<T> Boxed<T> {\n",
        "    pub fn new(v: T) -> Boxed<T> { Boxed { val: v } }\n",
        "    pub fn get(&self) -> T { self.val }\n",
        "}\n",
        "fn identity<T>(x: T) -> T { x }\n",
        "fn eval_either(e: MyEither<i64, str>) -> i64 {\n",
        "    match e { MyEither::Left(n) => n, MyEither::Right(_) => -1 }\n",
        "}\n",
        "fn main() -> i64 {\n",
        "    let b = Boxed::<i64>::new(21);\n",
        "    let bs = Boxed { val: \"ok\" };\n",
        "    let p = Pair::<i64, str> { a: identity::<i64>(b.get()), b: identity(bs.get()) };\n",
        "    let e1 = MyEither::<i64, str>::Left(identity(21));\n",
        "    let e2 = MyEither::<i64, str>::Right(\"no\");\n",
        "    assert_eq(p.b, \"ok\");\n",
        "    assert_eq(eval_either(e2), -1);\n",
        "    p.a + eval_either(e1) - 42\n}\n"
    );
    let ast_json = export_source_ast_json(src).expect("export generics ast json");
    assert!(ast_json.contains("\"type_params\":[\"T\"]"));
    let (_, code) = run_source_jit_with_opts(src, &[], CAP_ALL, vec![]).expect("generics jit");
    assert_eq!(code, 0);
}

#[test]
fn s3_2_generics_fmt_roundtrip() {
    let src = "struct Wrap<T> {\n    pub inner: T,\n}\n\nfn id<T>(x: T) -> T {\n    x\n}\n\nfn main() -> i64 {\n    let w = Wrap::<i64> { inner: 7 };\n    id::<i64>(w.inner) - 7\n}\n";
    let mut interner = helonium::intern::Interner::with_capacity(256);
    let tokens = helonium::lexer::lex(src, &mut interner).expect("lex");
    let mut ast = helonium::ast::Ast::with_capacity(64);
    helonium::parser::Parser::parse_module_into(&tokens, &interner, helonium::ast::ModId(0), &mut ast).expect("parse");
    let formatted = format_ast(&ast, &interner);
    assert!(formatted.contains("struct Wrap<T>"), "fmt: {formatted}");
    assert!(formatted.contains("fn id<T>(x: T) -> T"), "fmt: {formatted}");
    assert!(formatted.contains("Wrap::<i64>"), "fmt: {formatted}");
}

#[test]
fn s3_3_typed_holes_and_postfix_double_try() {
    let opts = VerifyOptions::default();
    let hole_src = concat!(
        "fn helper(y: i64) -> str {\n",
        "    let x: i64 = ??;\n",
        "    let _z = x + y;\n",
        "    ??\n}\n",
        "fn main() -> i64 { let _s = helper(5); 0 }\n"
    );
    let rep = verify_source_in_memory(hole_src, &opts);
    assert!(!rep.ok);
    assert!(rep.diagnostics.iter().any(|d| d.code == "E0901"));
    assert!(rep.holes.len() >= 2, "holes: {:?}", rep.holes);
    assert_eq!(rep.holes[0].expected_type, "i64");
    assert!(rep.holes[0].in_scope.iter().any(|(n, ty)| n == "y" && ty == "i64"));
    assert_eq!(rep.holes[1].expected_type, "str");
    assert!(rep.holes_json.contains("\"expected_type\":\"str\""));
    let full_json = rep.to_json();
    assert!(full_json.contains("\"holes\":["));

    let double_try_src = concat!(
        "fn double_unwrap(r: Option<Option<i64>>) -> Option<i64> {\n",
        "    Option::<i64>::Some(r??)\n}\n",
        "fn main() -> i64 {\n",
        "    let ok = Option::<Option<i64>>::Some(Option::<i64>::Some(42));\n",
        "    let res = double_unwrap(ok);\n",
        "    res.unwrap_or(0) - 42\n}\n"
    );
    assert_eq!(run_source_jit_with_opts(double_try_src, &[], CAP_ALL, vec![]).expect("x??").1, 0);
}

#[test]
fn s3_3_cli_check_json_reports_holes() {
    let bin = env!("CARGO_BIN_EXE_helo");
    let tmp = std::env::temp_dir().join(format!("helo_s3_hole_{}.hl", std::process::id()));
    fs::write(&tmp, "fn f(a: i64) -> i64 { ?? }\nfn main() -> i64 { f(1) }\n").unwrap();
    let out = Command::new(bin).args(["check", tmp.to_str().unwrap(), "--json"]).output().unwrap();
    let _ = fs::remove_file(&tmp);
    assert!(!out.status.success());
    let js = String::from_utf8_lossy(&out.stdout);
    assert!(js.contains("E0901") && js.contains("\"holes\":["), "stdout: {js}");
    assert!(js.contains("\"expected_type\":\"i64\""), "stdout: {js}");
}

#[test]
fn s3_4_static_interval_proofs_elision_and_o403() {
    let good_src = concat!(
        "fn sum_loop(s: &[i32]) -> i64 {\n",
        "    let mut acc = 0; let mut i = 0;\n",
        "    while i < s.len() { acc += s.get(i).to_i64(); i += 1; }\n",
        "    acc\n}\n",
        "fn inc_pos(x: i64) -> i64 requires x >= 0 ensures result >= 1 { x + 1 }\n",
        "fn main() -> i64 {\n",
        "    let mut b = Bytes::with_capacity(12); let mut k = 0; while k < 12 { b.push(0); k += 1; }\n",
        "    let s = b.as_mut_i32_slice(); s.set(0, (3).to_i32()); s.set(1, (4).to_i32()); s.set(2, (5).to_i32());\n",
        "    let total = sum_loop(b.as_i32_slice());\n",
        "    assert_eq(total, 12);\n",
        "    assert_eq(inc_pos(2), 3);\n    0\n}\n"
    );
    let rep = verify_source_in_memory(good_src, &VerifyOptions::default());
    assert!(rep.ok, "diags: {:?}", rep.diagnostics);
    let or = rep.oracle.expect("oracle");
    assert!(or.elided_bounds_checks >= 1, "expected elided checks, got {}", or.elided_bounds_checks);
    assert!(or.proven_contracts >= 1, "expected proven contracts, got {}", or.proven_contracts);
    let (_, ir) = check_source(good_src).expect("ir check");
    let sum_fn = ir.funcs.iter().find(|f| f.name.ends_with("sum_loop")).expect("sum_loop ir");
    let traps = sum_fn.insts.iter().filter(|i| matches!(i, Inst::Exit { .. })).count();
    assert_eq!(traps, 0, "while i < s.len() slice indexing must have 0 bounds traps");
    assert_eq!(run_source_jit_with_opts(good_src, &[], CAP_ALL, vec![]).expect("jit").1, 0);

    let bad_src = "fn impossible(x: i64) -> i64 requires x >= 10 ensures result < 5 { x + 1 }\nfn main() -> i64 { impossible(10) }\n";
    let bad_rep = verify_source_in_memory(bad_src, &VerifyOptions::default());
    assert!(!bad_rep.ok);
    assert!(bad_rep.diagnostics.iter().any(|d| d.code == "O403"), "expected O403: {:?}", bad_rep.diagnostics);
}
