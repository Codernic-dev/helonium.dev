// SPDX-License-Identifier: Apache-2.0

mod common;

use helonium::run_source_jit;

#[test]
fn test_v11_toml_parse_and_stringify() {
    let _guard = common::JIT_ARGS_LOCK.lock().unwrap_or_else(|e| e.into_inner());
    let src = r#"
#[derive(Json)]
struct ServerCfg { host: str, port: i64 }

fn main() -> i64 {
    let raw = "title = \"Helo App\"\nversion = 1\nenabled = true\npi = 3.14\n[server]\nhost = \"127.0.0.1\"\nport = 8080\n";
    let cfg = toml::parse(raw);
    assert_eq(cfg.get_str("title"), "Helo App");
    assert_eq(cfg.get_i64("version"), 1);
    assert_eq(cfg.get_bool("enabled"), true);
    assert_eq(cfg.get_str("server.host"), "127.0.0.1");
    assert_eq(cfg.get_i64("server.port"), 8080);
    let s = toml::stringify(cfg);
    assert_eq(s.contains("title = \"Helo App\""), true);
    assert_eq(s.contains("version = 1"), true);
    let from_struct = ServerCfg::from_json("{\"host\":\"localhost\",\"port\":9000}");
    assert_eq(from_struct.get_str("host"), "localhost");
    assert_eq(from_struct.get_i64("port"), 9000);
    0
}
"#;
    let res = run_source_jit(src, vec!["test.hl".to_string()]);
    let code = match res { Ok((_, c)) => c, Err(e) => panic!("failed: {:?}", e) };
    assert_eq!(code, 0);
}

#[test]
fn test_v11_csv_rfc4180_quoted_and_escaped() {
    let _guard = common::JIT_ARGS_LOCK.lock().unwrap_or_else(|e| e.into_inner());
    let src = r#"
fn main() -> i64 {
    let raw = "name,role,notes\n\"Turing, Alan\",\"Pioneer\",\"Father of CS\"\n\"Lovelace, Ada\",Countess,\"First \"\"programmer\"\"\"\n";
    assert_eq(csv::row_count(raw), 3);
    assert_eq(csv::cell(raw, 0, 0), "name");
    assert_eq(csv::cell(raw, 0, 1), "role");
    assert_eq(csv::cell(raw, 1, 0), "Turing, Alan");
    assert_eq(csv::cell(raw, 1, 1), "Pioneer");
    assert_eq(csv::cell(raw, 2, 0), "Lovelace, Ada");
    assert_eq(csv::cell(raw, 2, 2), "First \"programmer\"");
    let parsed = csv::parse(raw);
    assert_eq(parsed.len(), 3);
    let stringified = csv::stringify(parsed);
    assert_eq(csv::row_count(stringified), 3);
    assert_eq(csv::cell(stringified, 1, 0), "Turing, Alan");
    assert_eq(csv::cell(stringified, 2, 2), "First \"programmer\"");
    0
}
"#;
    let res = run_source_jit(src, vec!["test.hl".to_string()]);
    let code = match res { Ok((_, c)) => c, Err(e) => panic!("failed: {:?}", e) };
    assert_eq!(code, 0);
}

#[test]
fn test_v11_encoding_base64_hex_url_roundtrips() {
    let _guard = common::JIT_ARGS_LOCK.lock().unwrap_or_else(|e| e.into_inner());
    let src = r#"
fn main() -> i64 {
    let orig = Bytes::from_str("Helonium Sovereign v1.1 Data Standard!");
    let b64 = encoding::base64_encode(&orig);
    let dec_b64 = encoding::base64_decode(b64);
    assert_eq(dec_b64.to_utf8(), "Helonium Sovereign v1.1 Data Standard!");
    let hx = encoding::hex_encode(&orig);
    let dec_hex = encoding::hex_decode(hx);
    assert_eq(dec_hex.to_utf8(), "Helonium Sovereign v1.1 Data Standard!");
    let raw_url = "hello world/test?key=val&flag=1+2";
    let enc_url = encoding::url_encode(raw_url);
    assert_eq(enc_url.contains("%20"), true);
    assert_eq(enc_url.contains("%2F"), true);
    let dec_url = encoding::url_decode(enc_url);
    assert_eq(dec_url, raw_url);
    0
}
"#;
    let res = run_source_jit(src, vec!["test.hl".to_string()]);
    let code = match res { Ok((_, c)) => c, Err(e) => panic!("failed: {:?}", e) };
    assert_eq!(code, 0);
}

#[test]
fn test_v11_regex_nfa_matching_and_redos_immunity() {
    let _guard = common::JIT_ARGS_LOCK.lock().unwrap_or_else(|e| e.into_inner());
    let src = r#"
fn main() -> i64 {
    assert_eq(regex::is_match("a+b*c", "aaabbbc"), true);
    assert_eq(regex::is_match("^[0-9]+$", "123456"), true);
    assert_eq(regex::is_match("^[0-9]+$", "123a56"), false);
    assert_eq(regex::is_match("cat|dog", "my dog runs"), true);
    assert_eq(regex::find("\\d+", "items: 42 units"), "42");
    let matches = regex::find_all("\\w+", "one two three");
    assert_eq(matches.len(), 3);
    assert_eq(matches.get(0), "one");
    assert_eq(matches.get(1), "two");
    assert_eq(matches.get(2), "three");
    let replaced = regex::replace_all("\\d+", "v1-core-v2-extra", "NUM");
    assert_eq(replaced, "vNUM-core-vNUM-extra");
    let redos_pat = "a*a*a*a*b";
    let redos_text = "aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaac";
    assert_eq(regex::is_match(redos_pat, redos_text), false);
    0
}
"#;
    let res = run_source_jit(src, vec!["test.hl".to_string()]);
    let code = match res { Ok((_, c)) => c, Err(e) => panic!("failed: {:?}", e) };
    assert_eq!(code, 0);
}
