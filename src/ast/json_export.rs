// SPDX-License-Identifier: Apache-2.0

use crate::ast::{
    Ast, EnumDecl, FnDecl, ModDecl, ModId, Param, PortDecl, PortMethodSig, StructDecl, UseDecl,
};
use crate::intern::Interner;
use crate::lexer::scanner::lex;
use crate::parser::Parser;
use crate::span::{Diagnostic, SourceMap};

use super::json_export_expr::expr_to_json;
use super::json_export_stmt::{block_to_json, qstr, type_ref_to_json};
use super::json_span::{files_table_to_json, span_to_json};

fn params_to_json(params: &[Param], ast: &Ast, interner: &Interner) -> String {
    let items: Vec<String> = params
        .iter()
        .map(|p| {
            format!(
                "{{\"name\":{},\"mutable\":{},\"ty\":{},\"span\":{}}}",
                qstr(interner.resolve(p.name)),
                p.mutable,
                type_ref_to_json(p.ty, ast, interner),
                span_to_json(p.span)
            )
        })
        .collect();
    format!("[{}]", items.join(","))
}

fn mod_to_json(m: &ModDecl, interner: &Interner) -> String {
    format!(
        "{{\"mod_id\":{},\"is_pub\":{},\"name\":{},\"span\":{}}}",
        m.mod_id.0, m.is_pub, qstr(interner.resolve(m.name)), span_to_json(m.span)
    )
}

fn use_to_json(u: &UseDecl, interner: &Interner) -> String {
    let segs: Vec<String> = u.path.iter().map(|&s| qstr(interner.resolve(s))).collect();
    format!(
        "{{\"mod_id\":{},\"is_pub\":{},\"path\":[{}],\"is_glob\":{},\"span\":{}}}",
        u.mod_id.0, u.is_pub, segs.join(","), u.is_glob, span_to_json(u.span)
    )
}

fn port_method_to_json(m: &PortMethodSig, ast: &Ast, interner: &Interner) -> String {
    let ret = m.ret_ty.map(|t| type_ref_to_json(t, ast, interner)).unwrap_or_else(|| "null".to_string());
    let req = m.requires.map(|e| expr_to_json(e, ast, interner)).unwrap_or_else(|| "null".to_string());
    let ens = m.ensures.map(|e| expr_to_json(e, ast, interner)).unwrap_or_else(|| "null".to_string());
    format!(
        "{{\"name\":{},\"name_span\":{},\"mut_self\":{},\"params\":{},\"ret_ty\":{},\"requires\":{},\"ensures\":{},\"span\":{}}}",
        qstr(interner.resolve(m.name)),
        span_to_json(m.name_span),
        m.mut_self,
        params_to_json(&m.params, ast, interner),
        ret, req, ens, span_to_json(m.span)
    )
}

fn port_to_json(p: &PortDecl, ast: &Ast, interner: &Interner) -> String {
    let ms: Vec<String> = p.methods.iter().map(|m| port_method_to_json(m, ast, interner)).collect();
    format!(
        "{{\"mod_id\":{},\"is_pub\":{},\"name\":{},\"name_span\":{},\"methods\":[{}],\"span\":{}}}",
        p.mod_id.0, p.is_pub, qstr(interner.resolve(p.name)), span_to_json(p.name_span), ms.join(","), span_to_json(p.span)
    )
}

fn tparams_to_json(tps: &[crate::intern::Sym], interner: &Interner) -> String {
    let items: Vec<String> = tps.iter().map(|&s| qstr(interner.resolve(s))).collect();
    format!("[{}]", items.join(","))
}

fn struct_to_json(s: &StructDecl, ast: &Ast, interner: &Interner) -> String {
    let mock_for = s.is_mock_for.map(|m| qstr(interner.resolve(m))).unwrap_or_else(|| "null".to_string());
    let fs: Vec<String> = s
        .fields
        .iter()
        .map(|f| {
            format!(
                "{{\"is_pub\":{},\"is_inject\":{},\"name\":{},\"ty\":{},\"span\":{}}}",
                f.is_pub, f.is_inject, qstr(interner.resolve(f.name)), type_ref_to_json(f.ty, ast, interner), span_to_json(f.span)
            )
        })
        .collect();
    format!(
        "{{\"mod_id\":{},\"is_pub\":{},\"is_service\":{},\"is_mock_for\":{},\"type_params\":{},\"name\":{},\"name_span\":{},\"derive_copy\":{},\"derive_json\":{},\"repr_c\":{},\"repr_packed\":{},\"fields\":[{}],\"span\":{}}}",
        s.mod_id.0, s.is_pub, s.is_service, mock_for, tparams_to_json(&s.type_params, interner), qstr(interner.resolve(s.name)),
        span_to_json(s.name_span), s.derive_copy, s.derive_json, s.repr_c, s.repr_packed, fs.join(","), span_to_json(s.span)
    )
}

fn enum_to_json(e: &EnumDecl, ast: &Ast, interner: &Interner) -> String {
    let vs: Vec<String> = e
        .variants
        .iter()
        .map(|v| {
            let pl = v.payload.map(|t| type_ref_to_json(t, ast, interner)).unwrap_or_else(|| "null".to_string());
            format!("{{\"name\":{},\"payload\":{},\"span\":{}}}", qstr(interner.resolve(v.name)), pl, span_to_json(v.span))
        })
        .collect();
    format!(
        "{{\"mod_id\":{},\"is_pub\":{},\"type_params\":{},\"name\":{},\"name_span\":{},\"derive_copy\":{},\"variants\":[{}],\"span\":{}}}",
        e.mod_id.0, e.is_pub, tparams_to_json(&e.type_params, interner), qstr(interner.resolve(e.name)), span_to_json(e.name_span), e.derive_copy, vs.join(","), span_to_json(e.span)
    )
}

fn fn_to_json(f: &FnDecl, ast: &Ast, interner: &Interner) -> String {
    let itgt = f.impl_target.map(|s| qstr(interner.resolve(s))).unwrap_or_else(|| "null".to_string());
    let iport = f.impl_port.map(|s| qstr(interner.resolve(s))).unwrap_or_else(|| "null".to_string());
    let ret = f.ret_ty.map(|t| type_ref_to_json(t, ast, interner)).unwrap_or_else(|| "null".to_string());
    let req = f.requires.map(|e| expr_to_json(e, ast, interner)).unwrap_or_else(|| "null".to_string());
    let ens = f.ensures.map(|e| expr_to_json(e, ast, interner)).unwrap_or_else(|| "null".to_string());
    let cap_j = f.cap_mask.map(|c| c.to_string()).unwrap_or_else(|| "null".to_string());
    format!(
        "{{\"mod_id\":{},\"is_pub\":{},\"is_pure\":{},\"is_test\":{},\"is_export\":{},\"is_extern_c\":{},\"is_kernel\":{},\"cap_mask\":{},\"impl_target\":{},\"impl_port\":{},\"has_self\":{},\"type_params\":{},\"name\":{},\"name_span\":{},\"params\":{},\"ret_ty\":{},\"requires\":{},\"ensures\":{},\"body\":{},\"span\":{}}}",
        f.mod_id.0, f.is_pub, f.is_pure, f.is_test, f.is_export, f.is_extern_c, f.is_kernel, cap_j,
        itgt, iport, f.has_self, tparams_to_json(&f.type_params, interner), qstr(interner.resolve(f.name)), span_to_json(f.name_span),
        params_to_json(&f.params, ast, interner), ret, req, ens, block_to_json(&f.body, ast, interner), span_to_json(f.span)
    )
}

fn export_ast_body(ast: &Ast, interner: &Interner, files_field: Option<String>) -> String {
    let mods: Vec<String> = ast.mods.iter().map(|m| mod_to_json(m, interner)).collect();
    let uses: Vec<String> = ast.uses.iter().map(|u| use_to_json(u, interner)).collect();
    let ports: Vec<String> = ast.ports.iter().map(|p| port_to_json(p, ast, interner)).collect();
    let structs: Vec<String> = ast.structs.iter().map(|s| struct_to_json(s, ast, interner)).collect();
    let enums: Vec<String> = ast.enums.iter().map(|e| enum_to_json(e, ast, interner)).collect();
    let funcs: Vec<String> = ast.funcs.iter().map(|f| fn_to_json(f, ast, interner)).collect();
    let caps: Vec<String> = ast.mod_caps.iter().map(|(m, c)| format!("{{\"mod_id\":{},\"cap_mask\":{}}}", m.0, c)).collect();
    let files_part = files_field.map(|f| format!(",\"files\":{f}")).unwrap_or_default();
    format!(
        "{{\"schema\":\"helonium-ast-v2\"{files_part},\"mods\":[{}],\"uses\":[{}],\"ports\":[{}],\"structs\":[{}],\"enums\":[{}],\"funcs\":[{}],\"mod_caps\":[{}]}}",
        mods.join(","), uses.join(","), ports.join(","), structs.join(","), enums.join(","), funcs.join(","), caps.join(",")
    )
}

pub fn export_ast_json(ast: &Ast, interner: &Interner) -> String {
    export_ast_body(ast, interner, None)
}

/// Exports a multi-file project AST with its `SourceMap` file offset table.
pub fn export_project_ast_json(ast: &Ast, interner: &Interner, sm: &SourceMap) -> String {
    export_ast_body(ast, interner, Some(files_table_to_json(sm)))
}

pub fn export_source_ast_json(src: &str) -> Result<String, Vec<Diagnostic>> {
    let mut interner = Interner::with_capacity(src.len() / 16 + 128);
    let tokens = lex(src, &mut interner)?;
    let mut ast = Ast::with_capacity(tokens.kinds.len());
    Parser::parse_module_into(&tokens, &interner, ModId(0), &mut ast)?;
    Ok(export_ast_json(&ast, &interner))
}
