// SPDX-License-Identifier: Apache-2.0

use helonium::ast::{Ast, ModId};
use helonium::coc::CAP_ALL;
use helonium::intern::Interner;
use helonium::ir::Inst;
use helonium::lexer::lex;
use helonium::parser::Parser;
use helonium::sema::check_program;
use helonium::sema::smt_export::export_program_smt;
use helonium::{check_source, run_source_jit_with_opts, verify_source_in_memory, VerifyOptions};

#[test]
fn v20_relational_dbm_proves_max_and_elides_ensures_in_ir() {
    let src = concat!(
        "fn max2(a: i64, b: i64) -> i64\n",
        "    requires a >= 0 && b >= 0\n",
        "    ensures result >= a && result >= b\n",
        "{\n",
        "    if a >= b { a } else { b }\n",
        "}\n",
        "fn main() -> i64 {\n",
        "    let m = max2(10, 25);\n",
        "    assert_eq(m, 25);\n",
        "    0\n",
        "}\n",
    );
    let rep = verify_source_in_memory(src, &VerifyOptions::default());
    assert!(rep.ok, "diags: {:?}", rep.diagnostics);
    let or = rep.oracle.expect("oracle");
    assert!(or.proven_contracts >= 1, "expected proven relational postcondition");

    let (_, ir) = check_source(src).expect("ir check");
    let max_fn = ir.funcs.iter().find(|f| f.name.ends_with("max2")).expect("max2 ir");
    let traps = max_fn.insts.iter().filter(|i| matches!(i, Inst::Exit { .. })).count();
    assert_eq!(traps, 0, "proven internal requires + ensures must elide all IR contract traps");
    assert_eq!(run_source_jit_with_opts(src, &[], CAP_ALL, vec![]).expect("jit").1, 0);
}

#[test]
fn v20_relational_dbm_elides_mid_and_shifted_slice_bounds() {
    let src = concat!(
        "fn peek_mid_and_next(s: &[i32], lo: i64, hi: i64) -> i64\n",
        "    requires lo >= 0 && lo < hi && hi <= s.len()\n",
        "{\n",
        "    let mid = lo + (hi - lo) / 2;\n",
        "    let a = s.get(mid).to_i64();\n",
        "    let mut i = 0;\n",
        "    let mut sum = a;\n",
        "    while i + 1 < s.len() {\n",
        "        sum += s.get(i + 1).to_i64();\n",
        "        i += 1;\n",
        "    }\n",
        "    sum\n",
        "}\n",
        "fn main() -> i64 {\n",
        "    let mut b = Bytes::with_capacity(12);\n",
        "    let mut k = 0; while k < 12 { b.push(0); k += 1; }\n",
        "    let s = b.as_mut_i32_slice(); s.set(0, (1).to_i32()); s.set(1, (2).to_i32()); s.set(2, (3).to_i32());\n",
        "    let r = peek_mid_and_next(b.as_i32_slice(), 0, 3);\n",
        "    assert_eq(r, 7);\n",
        "    0\n",
        "}\n",
    );
    let rep = verify_source_in_memory(src, &VerifyOptions::default());
    assert!(rep.ok, "diags: {:?}", rep.diagnostics);
    let or = rep.oracle.expect("oracle");
    assert!(or.elided_bounds_checks >= 2, "expected mid and i+1 bounds checks elided, got {}", or.elided_bounds_checks);
    let (_, ir) = check_source(src).expect("ir");
    let f = ir.funcs.iter().find(|f| f.name.ends_with("peek_mid_and_next")).unwrap();
    let traps = f.insts.iter().filter(|i| matches!(i, Inst::Exit { .. })).count();
    assert_eq!(traps, 1, "only runtime requires trap should remain (0 bounds traps)");
    assert_eq!(run_source_jit_with_opts(src, &[], CAP_ALL, vec![]).expect("jit").1, 0);
}

#[test]
fn v20_interprocedural_callsite_o403_and_smt_export() {
    let bad = concat!(
        "fn need_pos(x: i64) -> i64 requires x > 0 { x + 1 }\n",
        "fn main() -> i64 { need_pos(-2) }\n",
    );
    let rep = verify_source_in_memory(bad, &VerifyOptions::default());
    assert!(!rep.ok);
    assert!(rep.diagnostics.iter().any(|d| d.code == "O403"), "expected callsite O403: {:?}", rep.diagnostics);

    let unproven = "fn tricky(x: i64, y: i64) -> i64 requires x > 0 ensures result > 0 { x * y }\nfn main() -> i64 { tricky(1, 2) }\n";
    let mut interner = Interner::with_capacity(64);
    let toks = lex(unproven, &mut interner).unwrap();
    let mut ast = Ast::with_capacity(toks.kinds.len());
    Parser::parse_module_into(&toks, &interner, ModId(0), &mut ast).unwrap();
    let checked = check_program(&ast, &interner).unwrap();
    let smt = export_program_smt(&ast, &checked, &interner);
    assert!(smt.contains("(set-logic QF_LIA)") && smt.contains("(check-sat)"), "smt: {smt}");
}
