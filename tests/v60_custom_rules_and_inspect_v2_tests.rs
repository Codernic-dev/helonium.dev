// SPDX-License-Identifier: Apache-2.0

use std::fs;
use std::path::PathBuf;
use std::time::{SystemTime, UNIX_EPOCH};

use helonium::inspect::inspect_path_json;
use helonium::loader::{load_project_from_path, BuildMode};
use helonium::oracle::run_oracles;
use helonium::sema::check_program_with_features;

fn tmp_dir(label: &str) -> PathBuf {
    let nanos = SystemTime::now().duration_since(UNIX_EPOCH).unwrap().as_nanos();
    let p = std::env::temp_dir().join(format!("helo_v60_{}_{}", label, nanos));
    fs::create_dir_all(p.join("src")).unwrap();
    p
}

#[test]
fn custom_rules_forbid_call_and_require_contract() {
    let dir = tmp_dir("rules");
    fs::write(
        dir.join("helo.toml"),
        "name = \"demo\"\n\n[[rules.custom]]\nid = \"C001\"\nkind = \"forbid_call\"\npattern = \"println\"\nscope = \"all\"\nmessage = \"Use logger\"\n\n[[rules.custom]]\nid = \"C002\"\nkind = \"require_contract\"\nscope = \"pub_fn\"\nmessage = \"Add requires clause\"\n",
    ).unwrap();
    fs::write(
        dir.join("src/main.hl"),
        "pub fn greet(x: i64) -> i64 {\n    println(\"hi\");\n    x + 1\n}\n#[capabilities(stdio)]\nfn main() -> i64 { greet(1) }\n",
    ).unwrap();
    let proj = load_project_from_path(&dir, BuildMode::Prod).map_err(|(_, d)| format!("{} diags", d.len())).unwrap();
    let cp = check_program_with_features(&proj.ast, &proj.mod_by_path, &proj.interner, &proj.enabled_features).unwrap();
    let errs = run_oracles(&proj, &cp).unwrap_err();
    let joined = errs.iter().map(|d| d.message.as_str()).collect::<Vec<_>>().join("\n");
    assert!(joined.contains("[C001] Use logger"), "got: {joined}");
    assert!(joined.contains("[C002] Add requires clause"), "got: {joined}");
    let _ = fs::remove_dir_all(&dir);
}

#[test]
fn custom_rules_cannot_override_security_oracle() {
    let dir = tmp_dir("override");
    fs::write(
        dir.join("helo.toml"),
        "name = \"demo\"\n\n[[rules.custom]]\nid = \"O501\"\nkind = \"forbid_literal\"\npattern = \"nope\"\n",
    ).unwrap();
    fs::write(dir.join("src/main.hl"), "fn main() -> i64 { 0 }\n").unwrap();
    let proj = load_project_from_path(&dir, BuildMode::Prod).map_err(|(_, d)| format!("{} diags", d.len())).unwrap();
    let cp = check_program_with_features(&proj.ast, &proj.mod_by_path, &proj.interner, &proj.enabled_features).unwrap();
    let errs = run_oracles(&proj, &cp).unwrap_err();
    assert!(errs.iter().any(|d| d.code == "O000" && d.message.contains("cannot override")));
    let _ = fs::remove_dir_all(&dir);
}

#[test]
fn inspect_v2_emits_structs_enums_calls_caps_and_diags() {
    let dir = tmp_dir("inspect_v2");
    fs::write(
        dir.join("helo.toml"),
        "name = \"arch\"\n\n[[rules.custom]]\nid = \"C003\"\nkind = \"forbid_literal\"\npattern = \"magic_bad\"\n",
    ).unwrap();
    fs::write(
        dir.join("src/main.hl"),
        "pub struct User { pub id: i64 }\npub enum Role { Admin, Viewer }\nfn helper(u: User) -> i64 { u.id }\n#[capabilities(stdio)]\nfn main() -> i64 {\n    let s = \"magic_bad\";\n    let u = User { id: 1 };\n    println(s);\n    helper(u)\n}\n",
    ).unwrap();
    let json = inspect_path_json(&dir).unwrap();
    assert!(json.contains("\"structs\":[{\"name\":\"User\""), "json: {json}");
    assert!(json.contains("\"enums\":[{\"name\":\"Role\""), "json: {json}");
    assert!(json.contains("\"calls\":[") && json.contains("\"to\":\"helper\""), "json: {json}");
    assert!(json.contains("\"capabilities\":[") && json.contains("\"stdio\""), "json: {json}");
    assert!(json.contains("\"diagnostics\":[") && json.contains("[C003]"), "json: {json}");
    let _ = fs::remove_dir_all(&dir);
}
