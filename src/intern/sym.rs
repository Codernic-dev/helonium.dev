// SPDX-License-Identifier: Apache-2.0

use super::interner::Interner;

#[derive(Copy, Clone, Debug, PartialEq, Eq, Hash, Default)]
pub struct Sym(pub u32);

#[derive(Copy, Clone, Debug, Default)]
pub struct WellKnownSyms {
    pub ty_i64: Sym,
    pub ty_f64: Sym,
    pub ty_bool: Sym,
    pub ty_str: Sym,
    pub ty_bytes: Sym,
    pub ty_vec: Sym,
    pub ty_db: Sym,
    pub ty_rows: Sym,
    pub ty_json: Sym,
    pub ty_server: Sym,
    pub ty_request: Sym,
    pub ty_http_resp: Sym,
    pub ty_task: Sym,
    pub ty_channel: Sym,
    pub ty_ai_model: Sym,

    pub mod_fs: Sym,
    pub mod_cli: Sym,
    pub mod_json: Sym,
    pub mod_http: Sym,
    pub mod_async: Sym,
    pub mod_ai: Sym,
    pub mod_ui: Sym,

    pub fn_main: Sym,
    pub fn_print: Sym,
    pub fn_println: Sym,
    pub fn_assert_eq: Sym,
    pub fn_to_str: Sym,
    pub fn_spawn: Sym,
    pub fn_wire: Sym,
    pub fn_schema: Sym,
    pub sym_self: Sym,
    pub sym_result: Sym,

    pub kw_port: Sym,
    pub kw_service: Sym,
    pub kw_inject: Sym,
    pub kw_mock: Sym,
    pub kw_requires: Sym,
    pub kw_ensures: Sym,

    pub attr_derive: Sym,
    pub attr_pure: Sym,
    pub attr_test: Sym,
    pub trait_copy: Sym,
    pub trait_json: Sym,
    pub wildcard: Sym,

    pub kw_extern: Sym,
    pub attr_export: Sym,
    pub attr_capabilities: Sym,
    pub ty_secret: Sym,
    pub ty_plugin: Sym,
    pub mod_ockham: Sym,
    pub mod_argon: Sym,
    pub mod_plugin: Sym,
    pub mod_deming: Sym,
    pub mod_dna: Sym,

    pub ty_map: Sym,
    pub ty_set: Sym,
    pub ty_option: Sym,
    pub ty_result: Sym,
    pub sym_some: Sym,
    pub sym_none: Sym,
    pub sym_ok: Sym,
    pub sym_err: Sym,
    pub attr_kernel: Sym,
    pub mod_simd: Sym,
    pub ty_tensor: Sym,
    pub ty_tape: Sym,
    pub ty_pdca: Sym,
    pub mod_sys: Sym,
    pub attr_repr: Sym,
    pub mod_toml: Sym, pub mod_csv: Sym, pub mod_encoding: Sym, pub mod_regex: Sym,
    pub mod_crypto: Sym, pub mod_auth: Sym, pub mod_ws: Sym, pub mod_pg: Sym,
    pub mod_redis: Sym, pub mod_time: Sym, pub mod_uuid: Sym, pub mod_log: Sym,
    pub ty_i8: Sym, pub ty_u8: Sym, pub ty_i32: Sym, pub ty_u32: Sym, pub ty_f32: Sym,
    pub ty_shared: Sym, pub ty_mutex: Sym, pub ty_rwlock: Sym, pub kw_move: Sym,
}

pub type Keywords = WellKnownSyms;

impl WellKnownSyms {
    pub fn new(interner: &mut Interner) -> Self {
        interner.kw
    }

    pub(crate) fn init(interner: &mut Interner) -> Self {
        let mut kw = Self::default();
        kw.init_types(interner);
        kw.init_mods(interner);
        kw.init_funcs(interner);
        kw.init_kws(interner);
        kw.init_attrs(interner);
        kw.init_extra(interner);
        super::sym_ext::init_containers_syms(&mut kw, interner);
        super::sym_ext::init_day1_stdlib_syms(&mut kw, interner);
        kw
    }

    fn init_types(&mut self, i: &mut Interner) {
        self.ty_i64 = i.intern("i64");
        self.ty_f64 = i.intern("f64");
        self.ty_bool = i.intern("bool");
        self.ty_str = i.intern("str");
        self.ty_bytes = i.intern("Bytes");
        self.ty_vec = i.intern("Vec");
        self.ty_db = i.intern("Db");
        self.ty_rows = i.intern("Rows");
        self.ty_json = i.intern("Json");
        self.ty_server = i.intern("Server");
        self.ty_request = i.intern("Request");
        self.ty_http_resp = i.intern("HttpResponse");
        self.ty_task = i.intern("Task");
        self.ty_channel = i.intern("Channel");
        self.ty_ai_model = i.intern("AiModel");
    }

    fn init_mods(&mut self, i: &mut Interner) {
        self.mod_fs = i.intern("fs");
        self.mod_cli = i.intern("cli");
        self.mod_json = i.intern("json");
        self.mod_http = i.intern("http");
        self.mod_async = i.intern("async");
        self.mod_ai = i.intern("ai");
    }

    fn init_funcs(&mut self, i: &mut Interner) {
        self.fn_main = i.intern("main");
        self.fn_print = i.intern("print");
        self.fn_println = i.intern("println");
        self.fn_assert_eq = i.intern("assert_eq");
        self.fn_to_str = i.intern("to_str");
        self.fn_spawn = i.intern("spawn");
        self.fn_wire = i.intern("wire");
        self.fn_schema = i.intern("schema");
        self.sym_self = i.intern("self");
        self.sym_result = i.intern("result");
    }

    fn init_kws(&mut self, i: &mut Interner) {
        self.kw_port = i.intern("port");
        self.kw_service = i.intern("service");
        self.kw_inject = i.intern("inject");
        self.kw_mock = i.intern("mock");
        self.kw_requires = i.intern("requires");
        self.kw_ensures = i.intern("ensures");
    }

    fn init_attrs(&mut self, i: &mut Interner) {
        self.attr_derive = i.intern("derive");
        self.attr_pure = i.intern("pure");
        self.attr_test = i.intern("test");
        self.trait_copy = i.intern("Copy");
        self.trait_json = i.intern("Json");
        self.wildcard = i.intern("_");
    }

    fn init_extra(&mut self, i: &mut Interner) {
        self.kw_extern = i.intern("extern");
        self.attr_export = i.intern("export");
        self.attr_capabilities = i.intern("capabilities");
        self.ty_secret = i.intern("Secret");
        self.ty_plugin = i.intern("Plugin");
        self.mod_ockham = i.intern("ockham");
        self.mod_argon = i.intern("argon");
        self.mod_plugin = i.intern("plugin");
        self.mod_deming = i.intern("deming");
        self.mod_dna = i.intern("dna");
    }
}
