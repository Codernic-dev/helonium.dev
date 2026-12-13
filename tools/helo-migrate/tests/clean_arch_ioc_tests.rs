// Copyright (c) Tadeop. All rights reserved.
// End-to-end Clean-Architecture IoC, Argon O501 secret remediation, Pirsig fn slicing, and native build test.

use std::fs;
use std::path::{Path, PathBuf};
use std::process::Command;

use helo_migrate::{convert_rust_to_helonium, ConvertOptions};

fn temp_dir(tag: &str) -> PathBuf {
    let dir = std::env::temp_dir().join(format!("helo_mig_{}_{}", tag, std::process::id()));
    let _ = fs::remove_dir_all(&dir);
    fs::create_dir_all(&dir).expect("mkdir temp");
    dir
}

fn write_cargo_and_domain(root: &Path) {
    fs::create_dir_all(root.join("src")).expect("mkdir src");
    let toml_txt = "[package]\nname = \"checkout_ioc\"\nversion = \"0.1.0\"\nedition = \"2021\"\n\n[dependencies]\nserde = \"1.0\"\nserde_json = \"1.0\"\n";
    fs::write(root.join("Cargo.toml"), toml_txt).expect("write Cargo.toml");
    let dom = concat!(
        "#[derive(Clone, Copy, Serialize, Deserialize)]\n",
        "pub struct OrderTicket { pub order_id: i64, pub cents: i64 }\n\n",
        "pub trait RiskGate { fn score_bps(&self, cents: i64) -> i64; }\n",
        "pub trait ReceiptStore { fn record(&mut self, order_id: i64, total: i64) -> bool; }\n\n",
        "pub struct CheckoutEngine<R: RiskGate, S: ReceiptStore> { risk: R, store: S, flat_fee: i64 }\n\n",
        "impl<R: RiskGate, S: ReceiptStore> CheckoutEngine<R, S> {\n",
        "    pub fn new(risk: R, store: S) -> Self { Self { risk, store, flat_fee: 50 } }\n",
        "    pub fn settle(&mut self, ticket: OrderTicket) -> i64 {\n",
        "        let surcharge = (ticket.cents * self.risk.score_bps(ticket.cents)) / 10000;\n",
        "        let total = ticket.cents + surcharge + self.flat_fee;\n",
        "        if self.store.record(ticket.order_id, total) { total } else { -1 }\n",
        "    }\n}\n",
    );
    fs::write(root.join("src/domain_engine.rs"), dom).expect("write domain_engine.rs");
}

fn write_long_rebate_fn(root: &Path) {
    let mut lines = vec![
        "pub fn compute_tiered_rebate(cents: i64) -> i64 {".to_string(),
        "    let mut acc: i64 = 0;".to_string(),
    ];
    for step in 1..=22 {
        lines.push(format!("    let band_{} = (cents / {}) % 7;", step, step * 10));
        lines.push(format!("    acc = acc + band_{};", step));
    }
    lines.push("    acc".to_string());
    lines.push("}".to_string());
    fs::write(root.join("src/rebate.rs"), lines.join("\n")).expect("write rebate.rs");
}

fn adapters_and_main_src() -> String {
    let p1 = concat!(
        "mod domain_engine;\nmod rebate;\n",
        "use domain_engine::{CheckoutEngine, OrderTicket, ReceiptStore, RiskGate};\n",
        "use rebate::compute_tiered_rebate;\n\n",
        "pub struct StaticRiskGate { pub base_bps: i64 }\n",
        "impl RiskGate for StaticRiskGate {\n",
        "    fn score_bps(&self, cents: i64) -> i64 { if cents > 10000 { self.base_bps + 50 } else { self.base_bps } }\n}\n\n",
        "pub struct MemoryReceiptStore { pub count: i64 }\n",
        "impl ReceiptStore for MemoryReceiptStore {\n",
        "    fn record(&mut self, _order_id: i64, total: i64) -> bool {\n",
        "        let _api_secret = \"sk-live-9876543210abcdef123456\";\n",
        "        self.count += 1;\n        total > 0\n    }\n}\n\n",
    );
    let p2 = concat!(
        "pub struct MockRiskGate { pub fixed_bps: i64 }\n",
        "impl RiskGate for MockRiskGate { fn score_bps(&self, _cents: i64) -> i64 { self.fixed_bps } }\n\n",
        "pub struct MockReceiptStore { pub recorded: i64 }\n",
        "impl ReceiptStore for MockReceiptStore {\n",
        "    fn record(&mut self, _order_id: i64, _total: i64) -> bool { self.recorded += 1; true }\n}\n\n",
        "fn main() {\n",
        "    let rg = StaticRiskGate { base_bps: 100 };\n",
        "    let mut st = MemoryReceiptStore { count: 0 };\n",
        "    let mut eng = CheckoutEngine::new(rg, st);\n",
        "    let settled = eng.settle(OrderTicket { order_id: 1, cents: 5000 });\n",
        "    let reb = compute_tiered_rebate(settled);\n",
        "    assert_eq!(settled, 5100);\n    assert!(reb >= 0);\n}\n\n",
        "#[test]\nfn test_checkout_with_mocks() {\n",
        "    let m_rg = MockRiskGate { fixed_bps: 200 };\n",
        "    let mut m_st = MockReceiptStore { recorded: 0 };\n",
        "    let mut eng = CheckoutEngine::new(m_rg, m_st);\n",
        "    assert_eq!(eng.settle(OrderTicket { order_id: 9, cents: 1000 }), 1070);\n}\n",
    );
    format!("{}{}", p1, p2)
}

#[test]
fn test_clean_arch_ioc_secret_slicing_and_native_binary() {
    let base = temp_dir("ioc");
    let (rust_dir, helo_dir) = (base.join("rust_app"), base.join("helo_app"));
    write_cargo_and_domain(&rust_dir);
    write_long_rebate_fn(&rust_dir);
    fs::write(rust_dir.join("src/main.rs"), adapters_and_main_src()).expect("write main.rs");

    let opts = ConvertOptions { verify: true, run_tests: true, build_native: true, emit_ffi_bridge: false, ..Default::default() };
    let out = convert_rust_to_helonium(&rust_dir, &helo_dir, opts).expect("convert_rust_to_helonium");
    let ver = out.verification.expect("verification report");
    if !ver.diagnostics.is_empty() {
        eprintln!("IOC DIAGNOSTICS:\n{}", ver.diagnostics.join("\n"));
    }
    assert_eq!(out.ports_extracted, 2);
    assert_eq!(out.services_wired, 1);
    assert!(out.mocks_synthesized >= 2);
    assert!(out.functions_sliced >= 1, "expected >40-line fn to be sliced");
    assert!(ver.check_ok && ver.oracle_ok);
    assert_eq!(ver.tests_ok, Some(true));
    assert_eq!(ver.native_build_ok, Some(true));

    let bin = helo_dir.join("build/checkout_ioc");
    assert!(bin.is_file(), "expected standalone native binary");
    assert!(Command::new(&bin).status().expect("exec native binary").success());

    let _ = fs::remove_dir_all(&base);
}
