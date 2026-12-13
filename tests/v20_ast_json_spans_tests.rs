// SPDX-License-Identifier: Apache-2.0

use helonium::ast::{
    export_ast_json, export_project_ast_json, export_source_ast_json, import_ast_json, Ast, ModId,
};
use helonium::intern::Interner;
use helonium::lexer::scanner::{lex, lex_with_offset};
use helonium::parser::Parser;
use helonium::rt::json::{parse_json_str, JsonVal};
use helonium::sema::check_program;
use helonium::span::{FileRole, SourceMap};

const SPAN_SRC: &str = r#"
pub struct Item {
    pub id: i64,
}

impl Item {
    pub fn get_id(&self) -> i64 { self.id }
}

fn helper(v: i64) -> i64 {
    let x = v + 1;
    x
}

fn main() -> i64 {
    let it = Item { id: 7 };
    let a = it.get_id();
    helper(a)
}
"#;

#[test]
fn v20_ast_json_v2_preserves_all_spans() {
    let json1 = export_source_ast_json(SPAN_SRC).expect("export v2");
    assert!(json1.contains("\"schema\":\"helonium-ast-v2\""));
    let (interner, ast) = import_ast_json(&json1).expect("import v2");
    let json2 = export_ast_json(&ast, &interner);
    assert_eq!(json1, json2, "v2 JSON roundtrip must be lossless");

    let f_main = ast.funcs.iter().find(|f| interner.resolve(f.name) == "main").unwrap();
    assert!(f_main.span.start > 0 && f_main.span.end > f_main.span.start);
    assert!(f_main.name_span.start > f_main.span.start);
    assert!(f_main.body.span.start >= f_main.name_span.end);
    for (i, sp) in ast.expr_spans.iter().enumerate() {
        assert!(sp.end > sp.start, "expr {i} lost its span");
    }
    for (i, sp) in ast.stmt_spans.iter().enumerate() {
        assert!(sp.end > sp.start, "stmt {i} lost its span");
    }
}

#[test]
fn v20_ast_json_sema_diag_spans_identical_after_import() {
    let bad_src = "fn broken(a: i64) -> i64 {\n    let x: str = a + 1;\n    x\n}\n";
    let mut i_dir = Interner::with_capacity(64);
    let toks = lex(bad_src, &mut i_dir).unwrap();
    let mut ast_dir = Ast::with_capacity(toks.kinds.len());
    Parser::parse_module_into(&toks, &i_dir, ModId(0), &mut ast_dir).unwrap();
    let diags_dir = check_program(&ast_dir, &i_dir).err().expect("direct sema must error");

    let json = export_ast_json(&ast_dir, &i_dir);
    let (i_imp, ast_imp) = import_ast_json(&json).expect("import v2");
    let diags_imp = check_program(&ast_imp, &i_imp).err().expect("imported sema must error");

    assert_eq!(diags_dir.len(), diags_imp.len());
    for (d1, d2) in diags_dir.iter().zip(diags_imp.iter()) {
        assert_eq!(d1.code, d2.code);
        assert_eq!(d1.labels[0].span, d2.labels[0].span);
    }
}

#[test]
fn v20_ast_json_project_files_and_v1_compat() {
    let mut sm = SourceMap::new();
    let src_a = "fn a() -> i64 { 1 }\n";
    let src_b = "fn b() -> i64 { 2 }\n";
    let (m0, base0) = sm.add_file("a", "a.hl", src_a, FileRole::Prod);
    let (m1, base1) = sm.add_file("b", "b.hl", src_b, FileRole::Prod);

    let mut interner = Interner::with_capacity(64);
    let mut ast = Ast::with_capacity(64);
    let t0 = lex_with_offset(src_a, base0, &mut interner).unwrap();
    Parser::parse_module_into(&t0, &interner, ModId(m0), &mut ast).unwrap();
    let t1 = lex_with_offset(src_b, base1, &mut interner).unwrap();
    Parser::parse_module_into(&t1, &interner, ModId(m1), &mut ast).unwrap();

    let proj_json = export_project_ast_json(&ast, &interner, &sm);
    assert!(proj_json.contains("\"files\":["));
    let parsed = parse_json_str(&proj_json).expect("valid json");
    assert!(matches!(parsed, JsonVal::Object(_)));
    let (imp_i, imp_ast) = import_ast_json(&proj_json).expect("import project json");
    assert_eq!(imp_ast.funcs.len(), 2);
    assert_eq!(imp_i.resolve(imp_ast.funcs[1].name), "b");

    let legacy_v1 = r#"{"schema":"helonium-ast-v1","mods":[],"uses":[],"ports":[],"structs":[],"enums":[],"funcs":[{"mod_id":0,"is_pub":false,"is_pure":false,"is_test":false,"is_export":false,"is_extern_c":false,"is_kernel":false,"impl_target":null,"impl_port":null,"has_self":false,"type_params":[],"name":"main","params":[],"ret_ty":{"kind":"Named","name":"i64"},"requires":null,"ensures":null,"body":{"stmts":[],"tail":{"kind":"Int","value":42}}}],"mod_caps":[]}"#;
    let (v1_i, v1_ast) = import_ast_json(legacy_v1).expect("v1 compat");
    assert_eq!(v1_i.resolve(v1_ast.funcs[0].name), "main");
    check_program(&v1_ast, &v1_i).expect("v1 imported AST typechecks");
}
