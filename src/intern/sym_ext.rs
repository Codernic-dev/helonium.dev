// SPDX-License-Identifier: Apache-2.0

use super::interner::Interner;
use super::sym::WellKnownSyms;

pub(crate) fn init_containers_syms(kw: &mut WellKnownSyms, i: &mut Interner) {
    kw.mod_ui = i.intern("ui");
    kw.ty_map = i.intern("Map");
    kw.ty_set = i.intern("Set");
    kw.ty_option = i.intern("Option");
    kw.ty_result = i.intern("Result");
    kw.sym_some = i.intern("Some");
    kw.sym_none = i.intern("None");
    kw.sym_ok = i.intern("Ok");
    kw.sym_err = i.intern("Err");
    kw.attr_kernel = i.intern("kernel");
    kw.mod_simd = i.intern("simd");
    kw.ty_tensor = i.intern("Tensor");
    kw.ty_tape = i.intern("Tape");
    kw.ty_pdca = i.intern("PdcaTrainer");
    kw.mod_sys = i.intern("sys");
    kw.attr_repr = i.intern("repr");
}

pub(crate) fn init_day1_stdlib_syms(kw: &mut WellKnownSyms, i: &mut Interner) {
    kw.mod_toml = i.intern("toml");
    kw.mod_csv = i.intern("csv");
    kw.mod_encoding = i.intern("encoding");
    kw.mod_regex = i.intern("regex");
    kw.mod_crypto = i.intern("crypto");
    kw.mod_auth = i.intern("auth");
    kw.mod_ws = i.intern("ws");
    kw.mod_pg = i.intern("pg");
    kw.mod_redis = i.intern("redis");
    kw.mod_time = i.intern("time");
    kw.mod_uuid = i.intern("uuid");
    kw.mod_log = i.intern("log");
    kw.ty_i8 = i.intern("i8");
    kw.ty_u8 = i.intern("u8");
    kw.ty_i32 = i.intern("i32");
    kw.ty_u32 = i.intern("u32");
    kw.ty_f32 = i.intern("f32");
    kw.ty_shared = i.intern("Shared");
    kw.ty_mutex = i.intern("Mutex");
    kw.ty_rwlock = i.intern("RwLock");
    kw.kw_move = i.intern("move");
}
