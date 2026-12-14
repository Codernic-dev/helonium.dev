// SPDX-License-Identifier: Apache-2.0

use helonium::check_source;

fn assert_borrow_err(src: &str, expected: &[&str], label: &str) {
    let diags = match check_source(src) {
        Ok(_) => panic!("[{label}] expected borrow error in {expected:?}, got Ok:\n{src}"),
        Err(d) => d,
    };
    let codes: Vec<&str> = diags.iter().map(|d| d.code).collect();
    assert!(codes.iter().any(|c| expected.contains(c)), "[{label}] expected {expected:?}, got {codes:?}: {diags:?}");
}

fn assert_borrow_ok(src: &str, label: &str) {
    if let Err(d) = check_source(src) {
        panic!("[{label}] expected Ok, got {d:?}:\n{src}");
    }
}

#[test]
fn nested_lifetime_and_multihop_escape_differential() {
    let nested_block = "fn f() -> &i64 { let r = { let x = 1; &x }; r }\nfn main() -> i64 { 0 }\n";
    let hop_chain = "fn f() -> &i64 { let x = 1; let a = &x; let b = a; b }\nfn main() -> i64 { 0 }\n";
    let struct_hop = "struct Wrap { r: &i64 }\nfn f() -> &i64 { let x = 1; let w = Wrap { r: &x }; w.r }\nfn main() -> i64 { 0 }\n";
    let valid_pass = "fn pick(a: &i64, _b: &i64) -> &i64 { a }\nfn main() -> i64 { let x = 9; let y = 3; let r = pick(&x, &y); *r }\n";
    assert_borrow_err(nested_block, &["E0515"], "nested_block_escape");
    assert_borrow_err(hop_chain, &["E0515"], "multihop_escape");
    assert_borrow_err(struct_hop, &["E0515"], "struct_wrap_escape");
    assert_borrow_ok(valid_pass, "valid_param_pass");
}

#[test]
fn branch_loop_and_closure_aliasing_differential() {
    let branch_ok = "fn main() -> i64 { let mut x = 1; if true { let r = &mut x; *r = 2; } x = 3; x }\n";
    let branch_bad = "fn main() -> i64 { let mut x = 1; let a = &mut x; if true { *a = 2; } else { x = 3; }; *a }\n";
    let loop_ok = "fn main() -> i64 { let mut x = 0; let mut i = 0; while i < 3 { let r = &mut x; *r = *r + 1; i += 1; } x }\n";
    let loop_bad = "fn main() -> i64 { let mut x = 0; let mut i = 0; let r = &mut x; while i < 2 { x = i; i += 1; } *r }\n";
    let closure_nll_ok = "fn main() -> i64 { let mut x = 5; let c = || x + 1; let v = c(); x = v + 1; x }\n";
    let closure_read_bad = "fn main() -> i64 { let mut x = 5; let r = &x; let c = || *r + 1; x = 6; c() }\n";
    assert_borrow_ok(branch_ok, "branch_disjoint_ok");
    assert_borrow_err(branch_bad, &["E0506"], "branch_write_under_mut");
    assert_borrow_ok(loop_ok, "loop_reborrow_ok");
    assert_borrow_err(loop_bad, &["E0506"], "loop_assign_under_outer_loan");
    assert_borrow_ok(closure_nll_ok, "closure_nll_end_ok");
    assert_borrow_err(closure_read_bad, &["E0506"], "closure_write_before_call");
}

#[test]
fn generated_borrow_graph_property_matrix() {
    let mut cases_checked = 0usize;
    for mut_loan in [false, true] {
        let borrow_expr = if mut_loan { "&mut x" } else { "&x" };
        for conflict in ["none", "write", "reborrow_mut", "read"] {
            for release_before_op in [false, true] {
                let op = match conflict {
                    "none" => "0",
                    "write" => "x = 7; 0",
                    "reborrow_mut" => "let b = &mut x; *b = 7; 0",
                    _ => "let v = x; v",
                };
                let body = if release_before_op {
                    format!("let u = *r; {op} + u")
                } else {
                    format!("let _t = {{ {op} }}; *r")
                };
                let src = format!("fn main() -> i64 {{ let mut x = 10; let r = {borrow_expr}; {body} }}\n");
                let should_pass = release_before_op
                    || conflict == "none"
                    || (!mut_loan && conflict == "read");
                let label = format!("mut={mut_loan} op={conflict} rel={release_before_op}");
                if should_pass {
                    assert_borrow_ok(&src, &label);
                } else {
                    assert_borrow_err(&src, &["E0499", "E0502", "E0503", "E0506"], &label);
                }
                cases_checked += 1;
            }
        }
    }
    assert_eq!(cases_checked, 16);
}
