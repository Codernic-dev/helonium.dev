// SPDX-License-Identifier: Apache-2.0

use std::collections::HashMap;

use crate::ast::{Ast, ModId};
use crate::intern::Interner;
use crate::span::Diagnostic;

use super::build_derives::validate_derives;
use super::build_enums::{register_enums, resolve_enum_variants};
use super::build_funcs::register_free_funcs;
use super::build_impls::register_impl_functions;
use super::build_imports::resolve_module_imports;
use super::build_init::init_global_env;
use super::build_layouts::compute_layouts;
use super::build_port_impls::validate_port_implementations;
use super::build_ports::{register_ports, resolve_port_methods};
use super::build_refs::precreate_reference_types;
use super::build_structs::{register_structs, resolve_struct_fields};
use super::env::GlobalEnv;

pub(super) fn build_global_env(
    ast: &Ast,
    mod_by_path: &HashMap<String, ModId>,
    interner: &Interner,
    diags: &mut Vec<Diagnostic>,
) -> GlobalEnv {
    let mut env = init_global_env(ast, mod_by_path);
    register_ports(ast, &mut env, interner, diags);
    register_structs(ast, &mut env, interner, diags);
    register_enums(ast, &mut env, interner, diags);
    register_free_funcs(ast, &mut env, interner, diags);
    resolve_module_imports(ast, mod_by_path, &mut env, interner, diags);
    precreate_reference_types(&mut env);
    resolve_port_methods(ast, &mut env, interner, diags);
    resolve_struct_fields(ast, &mut env, interner, diags);
    resolve_enum_variants(ast, &mut env, interner, diags);
    super::pre_intern::pre_intern_ast_types(ast, &mut env, interner, diags);
    compute_layouts(ast, &mut env, interner, diags);
    validate_derives(ast, &env, interner, diags);
    let port_impls = register_impl_functions(ast, &mut env, interner, diags);
    validate_port_implementations(port_impls, &mut env, interner, diags);
    env
}
