// SPDX-License-Identifier: Apache-2.0

mod common;

use std::fs;
use std::net::{Ipv4Addr, TcpListener};
use helonium::{check_project, check_source, run_source_jit};

const BROKEN_DISCOUNT_SRC: &str = r#"
#[pure]
fn broken_discount(price: i64) -> i64
    requires price > 0
    ensures result >= 0 && result <= price
{
    (price * 3) / 2
}
fn main() { println(broken_discount(100)); }
"#;

const AI_E2E_SRC: &str = r#"
#[derive(Copy, Json)]
struct FraudVerdict { verdict: str, confidence: i64, blocked: bool }

fn local_llm_gateway(srv: Server) -> i64 {
    let req = srv.accept();
    assert_eq(req.method(), "POST");
    assert_eq(req.path(), "/v1/chat/completions");
    let llm_json = "{\"choices\":[{\"message\":{\"content\":\"```json\\n{\\\"verdict\\\":\\\"clean\\\",\\\"confidence\\\":97,\\\"blocked\\\":false}\\n```\"}}]}";
    req.respond_json(200, llm_json);
    srv.close();
    1
}

fn main() -> i64 {
    let srv = Server::bind("__ADDR__");
    let bg = spawn(local_llm_gateway(srv));
    async::sleep_ms(5);
    let model = AiModel::endpoint("__URL__", "helo-guard-v1", "sk-test-local");
    let schema = FraudVerdict::schema();
    let parsed = model.ask_json("Classify order #77", schema);
    assert_eq(parsed.is_valid(), true);
    assert_eq(parsed.get_str("verdict"), "clean");
    assert_eq(parsed.get_i64("confidence"), 97);
    assert_eq(parsed.get_bool("blocked"), false);
    assert_eq(bg.await(), 1);
    0
}
"#;

fn assert_oracle_code(src: &str, code: &str) {
    let diags = match check_source(src) {
        Err(d) => d,
        Ok(_) => panic!("expected oracle failure for {}", code),
    };
    assert!(diags.iter().any(|d| d.code == code), "missing code {}", code);
}

fn assert_oracle_project_errors() {
    let bad_dir = common::make_work_dir("v03_bad_arch");
    let _ = fs::create_dir_all(bad_dir.join("src/domain"));
    let _ = fs::create_dir_all(bad_dir.join("mocks"));
    let _ = fs::write(bad_dir.join("helo.toml"), "[package]\nname = \"bad\"\n[oracles]\nmax_file_lines = 5000\n");
    let _ = fs::write(bad_dir.join("src/main.hl"), "fn main() { println(1); }\n");
    let e_o000 = check_project(&bad_dir).err().map(|e| e.diags).unwrap_or_default();
    assert!(e_o000.iter().any(|d| d.code == "O000"));

    let _ = fs::write(bad_dir.join("helo.toml"), "[package]\nname = \"bad\"\n[oracles]\nmax_file_lines = 200\n");
    let _ = fs::write(bad_dir.join("src/domain/logic.hl"), "pub fn leaky_domain() -> bool { fs::exists(\"x\") }\n");
    let _ = fs::write(bad_dir.join("src/main.hl"), "use domain::logic::leaky_domain;\nfn main() { println(leaky_domain()); }\n");
    let e_o304 = check_project(&bad_dir).err().map(|e| e.diags).unwrap_or_default();
    assert!(e_o304.iter().any(|d| d.code == "O304"));
    let _ = fs::remove_dir_all(&bad_dir);
}

#[test]
fn v03_oracle_anticheat_antimonolith_antivaporware_and_mock_rules() {
    assert_oracle_code("#[allow(dead_code)]\nfn main() { println(1); }\n", "O101");
    assert_oracle_code("// oracle-ignore\nfn main() { println(1); }\n", "O101");
    assert_oracle_code("fn main() { let x = 5; assert_eq(x, x); }\n", "O103");
    assert_oracle_code("fn main() { assert_eq(2 + 2, 4); }\n", "O103");
    assert_oracle_code("fn main() {\n    // TODO: finish later\n    println(1);\n}\n", "O201");
    assert_oracle_code("fn noop() {}\nfn main() { noop(); }\n", "O202");

    let fake_tax = "port TaxPort { fn calc(&self, amount: i64) -> i64; }\nstruct ProdTax { rate: i64 }\nimpl TaxPort for ProdTax { fn calc(&self, amount: i64) -> i64 { 42 } }\nservice Billing { inject tax: &TaxPort }\nimpl Billing { fn run(&self, a: i64) -> i64 { self.tax.calc(a) } }\nfn main() { let t = ProdTax { rate: 20 }; let b = Billing::wire(&t); println(b.run(100)); }";
    assert_oracle_code(fake_tax, "O202");
    assert_oracle_code("fn unused_vapor() -> i64 { 99 }\nfn main() { println(1); }\n", "O203");
    assert_oracle_code("port Clock { fn now(&self) -> i64; }\nmock FakeClock for Clock { fn now(&self) -> i64 { 100 } }\nfn main() { println(1); }", "O302");
    assert_oracle_code("struct RawRepo { id: i64 }\nservice BadSvc { inject repo: &RawRepo }\nfn main() { println(1); }", "O305");
    assert_oracle_code("#[pure]\nfn sneaky(x: i64) -> i64 { println(x); x + 1 }\nfn main() { assert_eq(sneaky(1), 2); }", "O401");

    assert_oracle_project_errors();
}

#[test]
fn v03_design_by_contract_and_live_ai_endpoint_ask_json() {
    let (exit_code, _) = common::compile_and_run_host("dbc_ensures_fail", BROKEN_DISCOUNT_SRC);
    assert_eq!(exit_code, 103);

    let listener = TcpListener::bind((Ipv4Addr::LOCALHOST, 0)).expect("bind ephemeral port");
    let addr = listener.local_addr().expect("local_addr").to_string();
    drop(listener);
    let url = format!("http://{addr}/v1/chat/completions");
    let src = AI_E2E_SRC.replace("__ADDR__", &addr).replace("__URL__", &url);
    let _guard = common::JIT_ARGS_LOCK.lock().unwrap_or_else(|e| e.into_inner());
    let res = run_source_jit(&src, vec!["ai_e2e.hl".to_string()]);
    let code = match res { Ok((_, c)) => c, Err(e) => panic!("ask_json failed: {:?}", e) };
    assert_eq!(code, 0);
}
