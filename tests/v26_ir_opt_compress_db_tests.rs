// SPDX-License-Identifier: Apache-2.0

mod common;

use helonium::ir::{FuncId, Inst, IrBinOp, IrFunc, LabelId, VReg};
use helonium::ir::opt::{devirt::run_devirt, licm::run_licm};
use helonium::{check_source, run_source_jit};

fn jit_ok(src: &str) -> i32 {
    let _g = common::JIT_ARGS_LOCK.lock().unwrap_or_else(|e| e.into_inner());
    match run_source_jit(src, vec![]) {
        Ok((_, code)) => code,
        Err(d) => panic!("JIT compile error: {d:?}"),
    }
}

#[test]
fn compress_deflate_and_lz4_roundtrip_jit() {
    let src = r#"
#[capabilities(pure)]
fn main() -> i64 {
    let raw = Bytes::from_str("hello helonium compress hello helonium compress hello helonium compress!");
    let orig_len = raw.len();
    let lz = raw.lz4_pack();
    if lz.len() >= orig_len { return 1; }
    let unlz = lz.lz4_unpack();
    if unlz.len() != orig_len { return 2; }
    if unlz.to_utf8() != raw.to_utf8() { return 3; }
    let df = raw.deflate();
    if df.len() >= orig_len { return 4; }
    let inf = df.inflate();
    if inf.len() != orig_len { return 5; }
    if inf.to_utf8() != raw.to_utf8() { return 6; }
    0
}
"#;
    assert_eq!(jit_ok(src), 0);
}

#[test]
fn ir_opt_licm_hoists_invariant_and_devirt_eliminates_branch() {
    let mut f = IrFunc {
        id: FuncId(0),
        name: "demo".to_string(),
        is_main: true,
        param_count: 0,
        param_kinds: vec![],
        vreg_count: 6,
        label_count: 3,
        local_stack_bytes: 16,
        src_file: "demo.hl".to_string(),
        src_line: 1,
        insts: vec![
            Inst::ConstInt { dst: VReg(0), val: 7 },
            Inst::Store64 { src: VReg(0), addr: VReg(1), offset: 8 },
            Inst::Load64 { dst: VReg(2), addr: VReg(1), offset: 8 },
            Inst::ConstInt { dst: VReg(3), val: 7 },
            Inst::BinOp { op: IrBinOp::Eq, dst: VReg(4), lhs: VReg(2), rhs: VReg(3) },
            Inst::Branch { cond: VReg(4), then_lbl: LabelId(1), else_lbl: LabelId(2) },
            Inst::Label(LabelId(1)),
            Inst::ConstInt { dst: VReg(5), val: 42 },
            Inst::Jump(LabelId(1)),
            Inst::Label(LabelId(2)),
            Inst::Ret { val: None },
        ],
    };
    run_devirt(&mut f);
    assert!(!f.insts.iter().any(|ins| matches!(ins, Inst::Branch { .. })));
    run_licm(&mut f);
    let lbl1 = f.insts.iter().position(|i| matches!(i, Inst::Label(LabelId(1)))).unwrap_or(999);
    let hoisted = f.insts.iter().position(|i| matches!(i, Inst::ConstInt { dst: VReg(5), val: 42 })).unwrap_or(999);
    assert!(hoisted < lbl1, "invariant const should hoist before loop label");
}

#[test]
fn ir_opt_e2e_loop_jit_preserves_semantics() {
    let src = r#"
#[capabilities(pure)]
fn main() -> i64 {
    let a: i64 = 10;
    let b: i64 = 32;
    let mut i: i64 = 0;
    let mut acc: i64 = 0;
    while i < 8 {
        let inv = a + b;
        acc = acc + inv;
        i = i + 1;
    }
    if acc == 336 { 0 } else { 1 }
}
"#;
    assert!(check_source(src).is_ok());
    assert_eq!(jit_ok(src), 0);
}

#[test]
fn db_open_pool_and_pg_pool_multithread_jit() {
    let src = r#"
#[capabilities(db, sys)]
fn worker(pool: i64, k: str, ch: Channel<i64>) -> i64 {
    let args: Vec<str> = Vec::new();
    let _rows = pg::pool_query_json(pool, "SELECT val FROM kv", &args);
    let _ins = k;
    ch.send(1);
    0
}

#[capabilities(db, sys)]
fn main() -> i64 {
    let mut db = Db::open_pool(":memory:", 4);
    db.kv_set("alpha", "42");
    let v = db.kv_get("alpha");
    if v != "42" { return 1; }

    let pgp = pg::pool_connect("pg://memory", 4);
    let empty: Vec<str> = Vec::new();
    let _ct = pg::pool_exec(pgp, "CREATE TABLE kv (k TEXT, val TEXT)", &empty);
    let mut p1: Vec<str> = Vec::new();
    p1.push("k1");
    p1.push("v1");
    let aff = pg::pool_exec(pgp, "INSERT INTO kv VALUES ($1, $2)", &p1);
    if aff < 1 { return 2; }

    let ch1: Channel<i64> = Channel::new();
    let ch2: Channel<i64> = Channel::new();
    let t1 = spawn(worker(pgp, "k1", ch1));
    let t2 = spawn(worker(pgp, "k1", ch2));
    let _a = t1.join();
    let _b = t2.join();

    let q = pg::pool_query_json(pgp, "SELECT k, val FROM kv", &empty);
    let js = q.stringify();
    if !js.contains("k1") { return 4; }
    0
}
"#;
    assert_eq!(jit_ok(src), 0);
}
