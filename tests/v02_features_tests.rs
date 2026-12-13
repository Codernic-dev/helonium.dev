// SPDX-License-Identifier: Apache-2.0

mod common;

use std::fs;
use std::process::Command;
use helonium::codegen::Target;
use helonium::{compile_source, run_source_jit};

const V02_IMPL_METHODS_SRC: &str = r#"
#[derive(Copy, Json)]
struct Meta { version: i64, active: bool }

#[derive(Json)]
struct Account { owner: str, credits: i64, meta: Meta }

impl Account {
    fn new(owner: str, credits: i64) -> Account {
        Account { owner: owner, credits: credits, meta: Meta { version: 2, active: true } }
    }
    fn deposit(&mut self, amount: i64) { self.credits += amount; }
    fn summary(&self) -> str { self.owner + ":" + to_str(self.credits) }
    fn into_credits(self) -> i64 { self.credits }
}

fn helper_bump(acc: &mut Account) { acc.deposit(25); }

fn main() -> i64 {
    let mut acc = Account::new("Alice \"A\"", 100);
    acc.deposit(50);
    helper_bump(&mut acc);
    assert_eq(acc.summary(), "Alice \"A\":175");
    let raw_json = acc.to_json();
    let parsed = json::parse(raw_json);
    assert_eq(parsed.is_valid(), true);
    assert_eq(parsed.get_str("owner"), "Alice \"A\"");
    assert_eq(parsed.get_i64("credits"), 175);
    let mut nums: Vec<i64> = Vec::new();
    nums.push(10); nums.push(20); nums.push(30); nums.set(1, 99);
    assert_eq(nums.len(), 3); assert_eq(nums.get(1), 99);
    assert_eq(nums.pop(), 30); assert_eq(nums.len(), 2);
    let mut words = Vec::<str>::new();
    words.push("  helo "); words.push("rust");
    assert_eq(words.get(0).trim(), "helo");
    assert_eq("42".parse_i64(), 42);
    assert_eq(acc.into_credits(), 175);
    0
}
"#;

#[test]
fn v02_impl_methods_vec_strings_and_derive_json() {
    let _guard = common::JIT_ARGS_LOCK.lock().unwrap_or_else(|e| e.into_inner());
    let res = run_source_jit(V02_IMPL_METHODS_SRC, vec!["test.hl".to_string()]);
    let code = match res { Ok((_, c)) => c, Err(e) => panic!("failed: {:?}", e) };
    assert_eq!(code, 0);
}

fn run_codesign_verify(_bin: &std::path::Path) {
    #[cfg(target_os = "macos")]
    {
        let cs = Command::new("codesign").args(["--verify", "--verbose=4"]).arg(_bin).output();
        if let Ok(c) = cs { assert!(c.status.success()); }
    }
}

#[test]
fn v02_fs_cli_and_standalone_codesign() {
    let work = common::make_work_dir("fs_cli_codesign");
    let work_str = work.to_str().unwrap_or(".").replace('\\', "/");
    let src = format!("fn main() {{\n    let mode = cli::flag_or(\"--mode\", \"default\");\n    let verbose = cli::has_flag(\"--verbose\");\n    assert_eq(mode, \"turbo\");\n    assert_eq(verbose, true);\n    let sub = \"{work_str}/nested\";\n    fs::mkdir_all(sub);\n    let fpath = sub + \"/note.txt\";\n    fs::write(fpath, \"alpha\");\n    fs::append(fpath, \"-beta\");\n    assert_eq(fs::exists(fpath), true);\n    assert_eq(fs::read_to_string(fpath), \"alpha-beta\");\n    let files = fs::list_dir(sub);\n    assert_eq(files.len(), 1);\n    assert_eq(files.get(0), \"note.txt\");\n    fs::remove(fpath);\n    assert_eq(fs::exists(fpath), false);\n    println(\"OK:\" + mode);\n}}\n");
    let art = match compile_source(&src, Target::host()) { Ok(a) => a, Err(e) => panic!("{:?}", e) };
    let bin_path = work.join(format!("app{}", Target::host().default_extension()));
    let _ = fs::write(&bin_path, &art.binary);
    #[cfg(unix)]
    { use std::os::unix::fs::PermissionsExt; if let Ok(m) = fs::metadata(&bin_path) { let mut p = m.permissions(); p.set_mode(0o755); let _ = fs::set_permissions(&bin_path, p); } }
    run_codesign_verify(&bin_path);
    let out = match Command::new(&bin_path).args(["--mode", "turbo", "--verbose"]).output() { Ok(o) => o, Err(e) => panic!("{:?}", e) };
    let _ = fs::remove_dir_all(&work);
    assert_eq!(out.status.code(), Some(0));
    assert_eq!(String::from_utf8_lossy(&out.stdout), "OK:turbo\n");
}

#[test]
fn v02_embedded_db_sql_and_kv_persistence() {
    let work = common::make_work_dir("db_persist");
    let db_file = work.join("store.helodb").to_str().unwrap_or("store.helodb").replace('\\', "/");
    let src = format!("fn main() -> i64 {{\n    let mut db = Db::open(\"{db_file}\");\n    db.kv_set(\"session\", \"xyz-999\");\n    assert_eq(db.kv_has(\"session\"), true);\n    assert_eq(db.kv_get(\"session\"), \"xyz-999\");\n    db.exec(\"CREATE TABLE users (id INT, name TEXT, score INT)\");\n    db.exec(\"INSERT INTO users VALUES (1, 'Ada', 95)\");\n    db.exec(\"INSERT INTO users VALUES (2, 'Linus', 88)\");\n    db.exec(\"INSERT INTO users VALUES (3, 'Grace', 99)\");\n    db.exec(\"UPDATE users SET score = 92 WHERE id = 2\");\n    db.exec(\"DELETE FROM users WHERE id = 1\");\n    db.close();\n    let mut db2 = Db::open(\"{db_file}\");\n    assert_eq(db2.kv_get(\"session\"), \"xyz-999\");\n    assert_eq(db2.kv_del(\"session\"), true);\n    assert_eq(db2.kv_has(\"session\"), false);\n    let rows = db2.query(\"SELECT id, name, score FROM users WHERE score >= 90 ORDER BY score DESC\");\n    assert_eq(rows.len(), 2);\n    assert_eq(rows.get_str(0, \"name\"), \"Grace\");\n    assert_eq(rows.get_i64(0, \"score\"), 99);\n    assert_eq(rows.get_str(1, \"name\"), \"Linus\");\n    assert_eq(rows.get_i64(1, \"score\"), 92);\n    let js = json::parse(db2.query_json(\"SELECT name FROM users ORDER BY score DESC LIMIT 1\"));\n    assert_eq(js.len(), 1);\n    assert_eq(js.at(0).get_str(\"name\"), \"Grace\");\n    db2.close();\n    0\n}}\n");
    let _guard = common::JIT_ARGS_LOCK.lock().unwrap_or_else(|e| e.into_inner());
    let code = match run_source_jit(&src, vec!["db_test.hl".to_string()]) { Ok((_, c)) => c, Err(e) => panic!("{:?}", e) };
    let _ = fs::remove_dir_all(&work);
    assert_eq!(code, 0);
}
