// SPDX-License-Identifier: Apache-2.0

pub mod ai;
pub mod async_rt;
pub mod bytes_rt;
pub mod bytes_store;
pub mod compress;
pub mod containers;
pub mod cpu_features;
pub mod crypto;
pub mod db;
pub mod deming;
pub mod dispatch_core;
pub mod dispatch_ext;
pub mod encoding;
pub mod ffi;
pub mod formats_toml_csv;
pub mod fs_cli;
pub mod gpu;
pub mod http;
pub mod json;
pub mod math_rt;
pub mod ockham;
pub mod ops;
pub mod ops_caps;
pub mod plugin_abi;
pub mod plugin_capsule;
pub mod plugin_capsule_v3;
pub(crate) mod plugin_os_ipc;
pub mod plugin_os_sandbox;
pub mod plugin_os_worker;
pub mod plugin_rt;
pub mod plugin_sandbox;
pub mod receipt;
pub mod regex_nfa;
mod regex_parse;
pub mod simd_fast;
pub mod tar_replay;
pub mod simd_par;
pub mod spin;
pub mod store;
pub mod sys_mem;
pub mod sys_mmap;
pub mod sys_proc;
pub mod telemetry;
pub mod time_uuid;
pub mod trap_jmp;
pub mod ui_sim;

pub use bytes_store::{alloc_bytes, read_bytes};
pub use containers::read_vec_strs;
pub use ffi::{helo_rt_call, helo_rt_exit, helo_rt_stdout_write, set_suppress_jit_stdout, slice_to_str};
pub use ops::{get_allowed_rt_mask, is_op_allowed_by_mask, set_allowed_rt_mask, RtOp};
pub use store::{
    alloc_rt_str, alloc_str, create_scalar_vec, create_str_vec, get_program_args, read_scalar_vec,
    read_str, set_program_args,
};

pub fn dispatch_op(op: u64, args_ptr: usize, rets_ptr: usize) -> u64 {
    match op {
        1..=9 => dispatch_core::dispatch_core_strings(op, args_ptr, rets_ptr),
        10..=19 => dispatch_core::dispatch_core_vecs(op, args_ptr, rets_ptr),
        20..=39 => fs_cli::dispatch(op, args_ptr, rets_ptr),
        40..=59 => json::dispatch(op, args_ptr, rets_ptr),
        60..=79 | 340..=355 => db::dispatch(op, args_ptr, rets_ptr),
        80..=99 | 320..=331 => http::dispatch_http(op, args_ptr, rets_ptr),
        100..=119 => async_rt::dispatch(op, args_ptr, rets_ptr),
        120..=139 => ai::dispatch(op, args_ptr, rets_ptr),
        140..=169 => dispatch_ext::dispatch_sovereign(op, args_ptr, rets_ptr),
        170..=189 => bytes_rt::dispatch(op, args_ptr, rets_ptr),
        190..=198 => ui_sim::dispatch(op, args_ptr, rets_ptr),
        200..=229 => containers::dispatch(op, args_ptr, rets_ptr),
        230..=269 | 435..=439 => deming::dispatch(op, args_ptr, rets_ptr),
        270..=279 => sys_mem::dispatch(op, args_ptr, rets_ptr),
        280..=285 => formats_toml_csv::dispatch(op, args_ptr, rets_ptr),
        286..=291 => encoding::dispatch(op, args_ptr, rets_ptr),
        292..=295 => regex_nfa::dispatch(op, args_ptr, rets_ptr),
        300..=313 => crypto::dispatch(op, args_ptr, rets_ptr),
        360..=367 => time_uuid::dispatch(op, args_ptr, rets_ptr),
        368..=370 => telemetry::dispatch(op, args_ptr, rets_ptr),
        371..=374 => dispatch_ext::dispatch_sovereign(op, args_ptr, rets_ptr),
        375..=385 => sys_mmap::dispatch(op, args_ptr, rets_ptr),
        390..=415 => math_rt::dispatch(op, args_ptr),
        420..=423 => sys_proc::dispatch(op, args_ptr, rets_ptr),
        430..=434 => gpu::dispatch(op, args_ptr, rets_ptr),
        440..=443 => containers::dispatch_free(op, args_ptr),
        444..=479 | 546..=556 => deming::dispatch(op, args_ptr, rets_ptr),
        480..=509 | 520..=530 => async_rt::dispatch(op, args_ptr, rets_ptr),
        510..=519 | 531..=537 => http::dispatch_http(op, args_ptr, rets_ptr),
        538..=541 => bytes_rt::dispatch(op, args_ptr, rets_ptr),
        542..=545 => db::dispatch(op, args_ptr, rets_ptr),
        557 => ai::dispatch(op, args_ptr, rets_ptr),
        570..=577 => tar_replay::dispatch_tar_and_budget(op, args_ptr, rets_ptr).unwrap_or(0),
        _ => dispatch_op_ext(op, args_ptr, rets_ptr),
    }
}

fn dispatch_op_ext(op: u64, args_ptr: usize, rets_ptr: usize) -> u64 {
    match op {
        580..=590 => http::dispatch_http(op, args_ptr, rets_ptr),
        596..=605 => db::dispatch(op, args_ptr, rets_ptr),
        610..=614 => crypto::dispatch(op, args_ptr, rets_ptr),
        620..=623 => compress::dispatch_zip_doc(op, args_ptr, rets_ptr),
        _ => 0,
    }
}
