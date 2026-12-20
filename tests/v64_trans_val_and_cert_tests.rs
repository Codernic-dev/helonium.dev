// SPDX-License-Identifier: Apache-2.0

use helonium::check_source;
use helonium::codegen::host_profile::select_host_profile;
use helonium::ir::opt::trans_val::{hash_canonical_ir, validate_module, validate_opt_pair, ValidationStatus};
use helonium::ir::{Inst, IrFunc, IrModule, LabelId, VReg};
use helonium::sema::qf_bv_export::export_fn_qf_bv;
use helonium::sema::rel_domain::MAX_DBM_VARS;
use helonium::verify::proof_cert::{
    build_certificate_with_hash, cert_to_json, verify_build_certificate, write_proof_cert_for_build, CERT_SCHEMA,
};

#[test]
fn qf_bv_export_and_dbm_headroom() {
    const { assert!(MAX_DBM_VARS >= 128); }
    let src = "pub fn add_pos(a: i64, b: i64) -> i64 requires a > 0 && b > 0 ensures result > a { a + b }\nfn main() -> i64 { add_pos(3, 4) }\n";
    let prog = helonium::loader::load_single_source(
        "qf_bv.hl", src, helonium::span::FileRole::Prod,
        helonium::loader::OracleConfig::default(), helonium::loader::BuildMode::Prod,
    ).expect("load");
    let q = export_fn_qf_bv(&prog.ast.funcs[0], &prog.ast, &prog.interner).expect("qf_bv query");
    assert!(q.contains("(set-logic QF_BV)"), "{q}");
    assert!(q.contains("(_ BitVec 64)"), "{q}");
    assert!(q.contains("bvsgt"), "{q}");
}

#[test]
fn trans_val_detects_real_mutations_and_not_checked() {
    let empty = IrModule { funcs: Vec::new(), main_func: None, strings: Vec::new(), uses_rt: false };
    assert_eq!(validate_module(&empty).status, ValidationStatus::NotChecked);

    let src = "fn f(n: i64) -> i64 { if n <= 1 { return n; } f(n - 1) + f(n - 2) }\nfn main() -> i64 { f(10) }\n";
    let (_, ir) = check_source(src).expect("check");
    let h1 = hash_canonical_ir(&ir);
    assert_eq!(validate_module(&ir).status, ValidationStatus::Verified);

    let mut bad_insts = ir.funcs[0].insts.clone();
    bad_insts.push(Inst::Jump(LabelId(9999)));
    let mut altered = ir_with_insts(&ir, bad_insts);
    assert_eq!(validate_module(&altered).status, ValidationStatus::Failed);

    let mut io_insts = ir.funcs[0].insts.clone();
    io_insts.push(Inst::PrintInt { val: VReg(0), newline: false });
    altered.funcs[0].insts = io_insts;
    assert!(validate_opt_pair(&ir.funcs[0], &altered.funcs[0]).is_err());
    assert!(validate_opt_pair(&altered.funcs[0], &ir.funcs[0]).is_err(), "dropping PrintInt must fail");

    let mut oob_str = ir.funcs[0].insts.clone();
    oob_str.push(Inst::ConstStrPtr { dst: VReg(0), str_id: 9999 });
    let oob_mod = ir_with_insts(&ir, oob_str);
    assert_eq!(validate_module(&oob_mod).status, ValidationStatus::Failed);

    let h2 = hash_canonical_ir(&altered);
    assert_ne!(h1, h2, "full canonical IR hash must change when an instruction changes");
}

#[test]
fn build_cert_project_dir_strict_and_verifier() {
    let dir = std::env::temp_dir().join(format!("helo_cert_test_{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).expect("mkdir");
    let src_file = dir.join("main.hl");
    let bin_file = dir.join("app.bin");
    let cert_file = dir.join("app.cert.json");
    let src = "fn main() -> i64 { 42 }\n";
    std::fs::write(&src_file, src).expect("write src");
    let bin_bytes = b"TEST_BINARY_PAYLOAD";
    std::fs::write(&bin_file, bin_bytes).expect("write bin");

    let (_, ir) = check_source(src).expect("check");
    write_proof_cert_for_build(&dir, "linux-x64", &ir, bin_bytes, &cert_file, true).expect("project cert ok");
    let json = std::fs::read_to_string(&cert_file).expect("read cert");
    assert!(json.contains(&format!("\"schema\":\"{CERT_SCHEMA}\"")));
    assert!(json.contains("\"validation_status\":\"verified\""));
    assert!(json.contains("\"funcs_checked\":1"));
    verify_build_certificate(&json, &bin_file).expect("verify matching bin");

    std::fs::write(&bin_file, b"TAMPERED_BINARY").expect("tamper");
    assert!(verify_build_certificate(&json, &bin_file).is_err(), "tampered binary must fail");

    let empty = IrModule { funcs: Vec::new(), main_func: None, strings: Vec::new(), uses_rt: false };
    assert!(write_proof_cert_for_build(&dir, "linux-x64", &empty, bin_bytes, &cert_file, true).is_err());

    let bad_cert = build_certificate_with_hash("linux-x64", "abc".to_string(), &empty, bin_bytes);
    assert_eq!(bad_cert.status, ValidationStatus::NotChecked);
    assert!(cert_to_json(&bad_cert).contains("\"validation_status\":\"not_checked\""));
    assert_eq!(select_host_profile(&ir), "core");
    let _ = std::fs::remove_dir_all(&dir);
}

fn ir_with_insts(base: &IrModule, insts: Vec<Inst>) -> IrModule {
    let funcs = base.funcs.iter().enumerate().map(|(i, f)| IrFunc {
        id: f.id, name: f.name.clone(), is_main: f.is_main, param_count: f.param_count,
        param_kinds: f.param_kinds.clone(), vreg_count: f.vreg_count, label_count: f.label_count,
        local_stack_bytes: f.local_stack_bytes, src_file: f.src_file.clone(), src_line: f.src_line,
        insts: if i == 0 { insts.clone() } else { f.insts.clone() },
    }).collect();
    IrModule { funcs, main_func: base.main_func, strings: base.strings.clone(), uses_rt: base.uses_rt }
}
