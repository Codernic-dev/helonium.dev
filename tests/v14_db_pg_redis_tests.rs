// SPDX-License-Identifier: Apache-2.0

mod common;

use helonium::run_source_jit;

#[test]
fn test_v14_db_transactions_commit_and_rollback() {
    let _guard = common::JIT_ARGS_LOCK.lock().unwrap_or_else(|e| e.into_inner());
    let src = r#"
fn main() -> i64 {
    let mut db = Db::open(":memory:");
    db.exec("CREATE TABLE accounts (id INT, bal INT)");
    db.exec("INSERT INTO accounts VALUES (1, 100)");

    db.begin();
    db.exec("INSERT INTO accounts VALUES (2, 200)");
    let r1 = db.query("SELECT id, bal FROM accounts ORDER BY id ASC");
    assert_eq(r1.len(), 2);
    db.rollback();

    let r2 = db.query("SELECT id, bal FROM accounts ORDER BY id ASC");
    assert_eq(r2.len(), 1);
    assert_eq(r2.get_i64(0, "bal"), 100);

    db.begin();
    db.exec("INSERT INTO accounts VALUES (3, 300)");
    db.commit();

    let r3 = db.query("SELECT id, bal FROM accounts ORDER BY id ASC");
    assert_eq(r3.len(), 2);
    assert_eq(r3.get_i64(1, "id"), 3);
    assert_eq(r3.get_i64(1, "bal"), 300);
    db.close();
    0
}
"#;
    let res = run_source_jit(src, vec!["db_tx_test.hl".to_string()]);
    match res {
        Ok((_, c)) => assert_eq!(c, 0),
        Err(e) => panic!("tx test failed: {:?}", e),
    }
}

#[test]
fn test_v14_db_parameterized_sql_injection_guard() {
    let _guard = common::JIT_ARGS_LOCK.lock().unwrap_or_else(|e| e.into_inner());
    let src = r#"
fn main() -> i64 {
    let mut db = Db::open(":memory:");
    db.exec("CREATE TABLE users (id INT, username TEXT, role TEXT)");
    db.exec("INSERT INTO users VALUES (1, 'alice', 'admin')");
    db.exec("INSERT INTO users VALUES (2, 'bob', 'guest')");

    let mut ins = Vec::<str>::new();
    let hostile = "' OR 1=1 --";
    ins.push(hostile);
    ins.push("injected");
    db.exec_params("INSERT INTO users VALUES (3, $1, $2)", &ins);

    let mut q = Vec::<str>::new();
    q.push(hostile);
    let r = db.query_params("SELECT id, username, role FROM users WHERE username = $1", &q);
    assert_eq(r.len(), 1);
    assert_eq(r.get_str(0, "username"), hostile);
    assert_eq(r.get_str(0, "role"), "injected");
    db.close();
    0
}
"#;
    let res = run_source_jit(src, vec!["db_param_test.hl".to_string()]);
    match res {
        Ok((_, c)) => assert_eq!(c, 0),
        Err(e) => panic!("injection guard test failed: {:?}", e),
    }
}

#[test]
fn test_v14_pg_wire_v3_codec_and_query() {
    let _guard = common::JIT_ARGS_LOCK.lock().unwrap_or_else(|e| e.into_inner());
    let src = r#"
fn main() -> i64 {
    let startup = pg::encode_startup("helo", "prod");
    assert_eq(startup.get(4), 0);
    assert_eq(startup.get(5), 3);
    assert_eq(startup.get(6), 0);
    assert_eq(startup.get(7), 0);
    let s_str = startup.to_utf8();
    assert_eq(s_str.contains("user"), true);
    assert_eq(s_str.contains("database"), true);

    let mut params = Vec::<str>::new();
    params.push("alpha");
    let qbuf = pg::encode_query("SELECT * FROM t WHERE name = $1", &params);
    assert_eq(qbuf.get(0), 81);

    let pg_h = pg::connect("pg://memory");
    assert_eq(pg_h >= 0, true);
    let mut empty_params = Vec::<str>::new();
    assert_eq(pg::exec(pg_h, "CREATE TABLE t (id INT, name TEXT)", &empty_params), 1);
    assert_eq(pg::exec(pg_h, "INSERT INTO t VALUES (1, $1)", &params), 1);

    let js = pg::query_json(pg_h, "SELECT id, name FROM t WHERE name = $1", &params);
    assert_eq(js.len(), 1);
    assert_eq(js.at(0).get_str("name"), "alpha");
    0
}
"#;
    let res = run_source_jit(src, vec!["pg_wire_test.hl".to_string()]);
    match res {
        Ok((_, c)) => assert_eq!(c, 0),
        Err(e) => panic!("pg wire test failed: {:?}", e),
    }
}

#[test]
fn test_v14_redis_resp_codec_and_session() {
    let _guard = common::JIT_ARGS_LOCK.lock().unwrap_or_else(|e| e.into_inner());
    let src = r#"
fn main() -> i64 {
    let mut cmd = Vec::<str>::new();
    cmd.push("SET");
    cmd.push("k");
    cmd.push("v");
    let enc = redis::encode_cmd(&cmd);
    assert_eq(enc.to_utf8(), "*3\r\n$3\r\nSET\r\n$1\r\nk\r\n$1\r\nv\r\n");

    let b1 = Bytes::from_str("+OK\r\n");
    assert_eq(redis::decode_reply(&b1), "OK");

    let b2 = Bytes::from_str("$5\r\nhello\r\n");
    assert_eq(redis::decode_reply(&b2), "hello");

    let r = redis::connect("redis://memory");
    assert_eq(r >= 0, true);
    assert_eq(redis::set(r, "session", "s-100"), true);
    assert_eq(redis::get(r, "session"), "s-100");
    assert_eq(redis::del(r, "session"), true);
    assert_eq(redis::get(r, "session"), "");
    0
}
"#;
    let res = run_source_jit(src, vec!["redis_resp_test.hl".to_string()]);
    match res {
        Ok((_, c)) => assert_eq!(c, 0),
        Err(e) => panic!("redis resp test failed: {:?}", e),
    }
}
