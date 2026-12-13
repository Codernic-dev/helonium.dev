// SPDX-License-Identifier: Apache-2.0

use helonium::check_source;

fn assert_has_code(src: &str, expected: &str) {
    let diags = match check_source(src) {
        Ok(_) => panic!("expected borrow error `{expected}`"),
        Err(d) => d,
    };
    let codes: Vec<&str> = diags.iter().map(|d| d.code).collect();
    assert!(codes.contains(&expected), "expected `{expected}`, got {codes:?}: {diags:?}");
}

#[test]
fn rejects_dangling_local_ref_returns_allows_param_ref() {
    assert_has_code("fn f() -> &i64 { let x = 1; &x }\nfn main() -> i64 { 0 }\n", "E0515");
    assert_has_code("fn f() -> &i64 { let x = 1; let r = &x; return r; }\nfn main() -> i64 { 0 }\n", "E0515");
    let ok = "fn id(p: &i64) -> &i64 { p }\nfn main() -> i64 { let x = 7; let r = id(&x); *r }\n";
    assert!(check_source(ok).is_ok());
}

#[test]
fn rejects_conflicting_reborrows_and_writes_under_reborrow() {
    let dbl_mut = "fn f(r: &mut i64) -> i64 { let a = &mut *r; let b = &mut *r; *a + *b }\nfn main() -> i64 { 0 }\n";
    assert_has_code(dbl_mut, "E0499");
    let shared_then_mut = "fn f(r: &mut i64) -> i64 { let a = &*r; let b = &mut *r; *a + *b }\nfn main() -> i64 { 0 }\n";
    assert_has_code(shared_then_mut, "E0502");
    let assign_under_shared = "fn f(r: &mut i64) -> i64 { let a = &*r; *r = 10; *a }\nfn main() -> i64 { 0 }\n";
    assert_has_code(assign_under_shared, "E0506");
}

#[test]
fn rejects_read_while_mutably_reborrowed() {
    let deref_read = "fn f(r: &mut i64) -> i64 { let m = &mut *r; let v = *r; *m + v }\nfn main() -> i64 { 0 }\n";
    assert_has_code(deref_read, "E0503");
    let field_read = concat!(
        "struct Pair { a: i64, b: i64 }\n",
        "fn f(p: &mut Pair) -> i64 { let m = &mut *p; let v = p.a; m.b + v }\n",
        "fn main() -> i64 { 0 }\n",
    );
    assert_has_code(field_read, "E0503");
}

#[test]
fn merges_branch_loans_and_propagates_struct_init_lifetimes() {
    let if_loan = "fn main() -> i64 {\n    let mut x = 1; let mut y = 2;\n    let r = if true { &mut x } else { &mut y };\n    x = 3; *r\n}\n";
    assert_has_code(if_loan, "E0506");
    let holder = concat!(
        "struct Holder { r: &i64 }\n",
        "fn main() -> i64 { let mut x = 1; let h = Holder { r: &x }; x = 2; *h.r }\n",
    );
    assert_has_code(holder, "E0506");
}

#[test]
fn rejects_loop_continue_after_move_and_closure_capture_mutation() {
    let cont_mv = concat!(
        "struct Own { v: i64 }\nfn eat(o: Own) -> i64 { o.v }\n",
        "fn main() -> i64 { let o = Own { v: 1 }; let mut i = 0; loop { if i > 0 { break; } i = i + 1; let _ = eat(o); continue; } 0 }\n",
    );
    assert_has_code(cont_mv, "E0382");
    let closure_loan = "fn main() -> i64 { let mut x = 5; let c = || { x = x + 1; x }; x = 6; c() }\n";
    assert_has_code(closure_loan, "E0506");
    let closure_move_conflict = concat!(
        "struct Own { v: i64 }\nfn eat(o: Own) -> i64 { o.v }\n",
        "fn main() -> i64 { let o = Own { v: 1 }; let c = || o.v; let _ = eat(o); c() }\n",
    );
    assert_has_code(closure_move_conflict, "E0505");
}

#[test]
fn allows_nested_move_closures_with_http_serve_workers() {
    let src = concat!(
        "struct HitCount { n: i64 }\n",
        "fn main() -> i64 {\n",
        "    let srv = Server::bind(\"127.0.0.1:0\");\n",
        "    let stop_srv = srv.clone();\n",
        "    let hits = Shared::new(HitCount { n: 0 });\n",
        "    let h_srv = hits.clone();\n",
        "    let wt = spawn(move || {\n",
        "        srv.serve_workers(2, move |req: Request| {\n",
        "            if req.path() == \"/stop\" { req.respond_text(200, \"bye\"); stop_srv.close(); return; }\n",
        "            let c = h_srv.with(|st: &mut HitCount| -> i64 { st.n = st.n + 1; st.n });\n",
        "            req.respond_json(200, \"{\\\"hit\\\":\" + to_str(c) + \"}\");\n",
        "        });\n",
        "    });\n",
        "    let _ = wt.await(); 0\n",
        "}\n",
    );
    if let Err(d) = check_source(src) {
        panic!("nested move closures rejected: {d:?}");
    }
}
