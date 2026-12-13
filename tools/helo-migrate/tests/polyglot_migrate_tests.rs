// Copyright (c) Tadeop. All rights reserved.
// Polyglot migration tests for Python, TypeScript, and Go frontends in `helo-migrate`.

use std::fs;
use std::path::PathBuf;
use helo_migrate::{convert_polyglot_to_helonium, ConvertOptions, SourceLang};

fn temp_dir(tag: &str) -> PathBuf {
    let dir = std::env::temp_dir().join(format!("helo_poly_{}_{}", tag, std::process::id()));
    let _ = fs::remove_dir_all(&dir);
    fs::create_dir_all(&dir).expect("mkdir temp");
    dir
}

#[test]
fn test_python_migration_clean_architecture() {
    let base = temp_dir("py");
    let (src_dir, out_dir) = (base.join("py_src"), base.join("helo_out"));
    fs::create_dir_all(&src_dir).expect("mkdir py_src");

    let py_service = concat!(
        "class PaymentPort:\n",
        "    def charge(self, amount: int) -> int:\n",
        "        pass\n\n",
        "class CheckoutService:\n",
        "    def __init__(self, port: PaymentPort):\n",
        "        self.port = port\n\n",
        "    def process_order(self, price: int) -> int:\n",
        "        return self.port.charge(price)\n\n",
        "def compute_total(base: int) -> int:\n",
        "    return base + 10\n",
    );
    fs::write(src_dir.join("checkout.py"), py_service).expect("write checkout.py");

    let py_test = concat!(
        "def test_checkout_execution():\n",
        "    assert compute_total(100) == 110\n",
    );
    fs::write(src_dir.join("test_checkout.py"), py_test).expect("write test_checkout.py");

    let opts = ConvertOptions {
        from_lang: SourceLang::Python,
        verify: true,
        run_tests: true,
        ..Default::default()
    };
    let rep = convert_polyglot_to_helonium(&src_dir, &out_dir, opts).expect("convert python");
    assert!(rep.ports_extracted >= 1, "expected at least 1 port");
    assert!(rep.services_wired >= 1, "expected at least 1 wired service");

    let ver = rep.verification.expect("verification report");
    assert!(ver.check_ok, "Sema check failed: {:?}", ver.diagnostics);
    assert!(ver.oracle_ok, "Oracle audit failed: {:?}", ver.diagnostics);
    assert_eq!(ver.tests_ok, Some(true), "JIT test execution failed");

    let _ = fs::remove_dir_all(&base);
}

#[test]
fn test_typescript_migration_clean_architecture() {
    let base = temp_dir("ts");
    let (src_dir, out_dir) = (base.join("ts_src"), base.join("helo_out"));
    fs::create_dir_all(&src_dir).expect("mkdir ts_src");

    let ts_service = concat!(
        "export interface NotifierPort {\n",
        "    notify(code: number): number;\n",
        "}\n\n",
        "export class AlertService {\n",
        "    constructor(private notifier: NotifierPort) {}\n\n",
        "    send_alert(level: number): number {\n",
        "        return this.notifier.notify(level);\n",
        "    }\n",
        "}\n\n",
        "export function compute_discount(price: number): number {\n",
        "    return price - 10;\n",
        "}\n",
    );
    fs::write(src_dir.join("alert.ts"), ts_service).expect("write alert.ts");

    let ts_test = concat!(
        "function test_alert_flow() {\n",
        "    expect(compute_discount(50)).toBe(40);\n",
        "}\n",
    );
    fs::write(src_dir.join("alert.test.ts"), ts_test).expect("write alert.test.ts");

    let opts = ConvertOptions {
        from_lang: SourceLang::TypeScript,
        verify: true,
        run_tests: true,
        ..Default::default()
    };
    let rep = convert_polyglot_to_helonium(&src_dir, &out_dir, opts).expect("convert ts");
    assert!(rep.ports_extracted >= 1, "expected at least 1 port");
    assert!(rep.services_wired >= 1, "expected at least 1 wired service");

    let ver = rep.verification.expect("verification report");
    assert!(ver.check_ok, "Sema check failed: {:?}", ver.diagnostics);
    assert!(ver.oracle_ok, "Oracle audit failed: {:?}", ver.diagnostics);
    assert_eq!(ver.tests_ok, Some(true), "JIT test execution failed");

    let _ = fs::remove_dir_all(&base);
}

#[test]
fn test_go_migration_clean_architecture() {
    let base = temp_dir("go");
    let (src_dir, out_dir) = (base.join("go_src"), base.join("helo_out"));
    fs::create_dir_all(&src_dir).expect("mkdir go_src");

    let go_service = concat!(
        "package billing\n\n",
        "type LedgerPort interface {\n",
        "    recordentry(cents int64) int64\n",
        "}\n\n",
        "type BillingService struct {\n",
        "    ledger LedgerPort\n",
        "}\n\n",
        "func (s *BillingService) ProcessBill(cents int64) int64 {\n",
        "    return s.ledger.recordentry(cents)\n",
        "}\n\n",
        "func calculate_fee(amount int64) int64 {\n",
        "    return amount + 5\n",
        "}\n",
    );
    fs::write(src_dir.join("billing.go"), go_service).expect("write billing.go");

    let go_test = concat!(
        "package billing\n\n",
        "func TestBillingExecution() {\n",
        "    res := calculate_fee(20)\n",
        "    assert_eq(res, 25)\n",
        "}\n",
    );
    fs::write(src_dir.join("billing_test.go"), go_test).expect("write billing_test.go");

    let opts = ConvertOptions {
        from_lang: SourceLang::Go,
        verify: true,
        run_tests: true,
        ..Default::default()
    };
    let rep = convert_polyglot_to_helonium(&src_dir, &out_dir, opts).expect("convert go");
    assert!(rep.ports_extracted >= 1, "expected at least 1 port");
    assert!(rep.services_wired >= 1, "expected at least 1 wired service");

    let ver = rep.verification.expect("verification report");
    assert!(ver.check_ok, "Sema check failed: {:?}", ver.diagnostics);
    assert!(ver.oracle_ok, "Oracle audit failed: {:?}", ver.diagnostics);
    assert_eq!(ver.tests_ok, Some(true), "JIT test execution failed");

    let _ = fs::remove_dir_all(&base);
}
