// SPDX-License-Identifier: Apache-2.0

use crate::rt::ffi::{read_arg, slice_to_str, write_ret};
use crate::rt::store::alloc_rt_str;
use crate::rt::{ai, ockham, plugin_abi, plugin_capsule, plugin_rt, plugin_sandbox, receipt, RtOp};

fn dispatch_guest_plugin(op: u64, args_ptr: usize, rets_ptr: usize) -> Option<u64> {
    match op {
        x if x == RtOp::PluginGuestMethod as u64 => {
            let (p, l) = alloc_rt_str(plugin_rt::get_plugin_args().0);
            write_ret(rets_ptr, 0, p);
            write_ret(rets_ptr, 1, l);
            Some(0)
        }
        x if x == RtOp::PluginGuestArg0 as u64 => Some(plugin_rt::get_plugin_args().1 as u64),
        x if x == RtOp::PluginGuestArg1 as u64 => Some(plugin_rt::get_plugin_args().2 as u64),
        x if x == RtOp::PluginGuestRet as u64 => {
            plugin_rt::set_plugin_ret(read_arg(args_ptr, 0) as i64);
            Some(0)
        }
        x if x == RtOp::PluginGuestInputBytes as u64 => Some(plugin_sandbox::get_input_bytes_handle()),
        x if x == RtOp::PluginGuestRetBytes as u64 => {
            plugin_sandbox::set_ret_bytes_handle(read_arg(args_ptr, 0));
            Some(0)
        }
        x if x == RtOp::PluginFuelTick as u64 => Some(plugin_sandbox::tick_fuel(read_arg(args_ptr, 0) as i64)),
        x if x == RtOp::PluginGuestExit as u64 => {
            plugin_sandbox::record_trap(plugin_sandbox::PluginTrap::GuestExit(read_arg(args_ptr, 0) as i32));
            Some(0)
        }
        x if x == RtOp::PluginLastTrap as u64 => {
            let (p, l) = alloc_rt_str(plugin_sandbox::last_trap());
            write_ret(rets_ptr, 0, p);
            write_ret(rets_ptr, 1, l);
            Some(0)
        }
        _ => None,
    }
}

fn dispatch_plugins(op: u64, args_ptr: usize) -> Option<u64> {
    let a = |i: usize| read_arg(args_ptr, i);
    match op {
        x if x == RtOp::ExternCCall as u64 => {
            if plugin_sandbox::is_pure_sandbox() || (crate::rt::get_allowed_rt_mask() & crate::coc::CAP_FFI) == 0 {
                plugin_sandbox::record_trap(plugin_sandbox::PluginTrap::CapDenied(RtOp::ExternCCall as u32));
                return Some(0);
            }
            let sym = slice_to_str(a(0), a(1));
            let argc = (a(2) as usize).min(4);
            let mut c_args = [0u64; 4];
            for (i, slot) in c_args.iter_mut().enumerate().take(argc) { *slot = a(3 + i); }
            Some(plugin_capsule::call_extern_c_i64(sym, &c_args[..argc]).unwrap_or(0))
        }
        x if x == RtOp::PluginLoad as u64 => {
            Some(plugin_rt::load_plugin(slice_to_str(a(0), a(1)), slice_to_str(a(2), a(3)), a(4) as u32).unwrap_or(0))
        }
        x if x == RtOp::PluginReload as u64 => Some(u64::from(plugin_rt::reload_plugin(a(0), slice_to_str(a(1), a(2))))),
        x if x == RtOp::PluginCallI64 as u64 => {
            Some(plugin_rt::call_plugin_i64(a(0), slice_to_str(a(1), a(2)), a(3) as i64, a(4) as i64) as u64)
        }
        x if x == RtOp::PluginCallBytes as u64 => {
            Some(plugin_abi::call_plugin_bytes(a(0), slice_to_str(a(1), a(2)), a(3)))
        }
        x if x == RtOp::PluginCallBounded as u64 => {
            Some(plugin_abi::call_plugin_bounded(a(0), slice_to_str(a(1), a(2)), a(3), a(4) as i64, a(5) as i64))
        }
        _ => None,
    }
}

fn dispatch_security_plugin(op: u64, args_ptr: usize, rets_ptr: usize) -> u64 {
    if let Some(res) = dispatch_guest_plugin(op, args_ptr, rets_ptr) { return res; }
    if op == RtOp::SecretSeal as u64 {
        let s = slice_to_str(read_arg(args_ptr, 0), read_arg(args_ptr, 1)).to_string();
        return receipt::seal_secret(s);
    }
    if op == RtOp::SecretEnv as u64 {
        let s = slice_to_str(read_arg(args_ptr, 0), read_arg(args_ptr, 1));
        return receipt::secret_from_env(s);
    }
    if op == RtOp::SecretExposeAuth as u64 {
        let (p, l) = alloc_rt_str(receipt::expose_secret(read_arg(args_ptr, 0)));
        write_ret(rets_ptr, 0, p);
        write_ret(rets_ptr, 1, l);
        return 0;
    }
    if (153..=155).contains(&op) {
        return ai::dispatch(op, args_ptr, rets_ptr);
    }
    dispatch_plugins(op, args_ptr).unwrap_or(0)
}

pub fn dispatch_sovereign(op: u64, args_ptr: usize, rets_ptr: usize) -> u64 {
    if op == RtOp::OckhamCompress as u64 {
        let s = slice_to_str(read_arg(args_ptr, 0), read_arg(args_ptr, 1));
        let (p, l) = alloc_rt_str(ockham::compress_prompt(s));
        write_ret(rets_ptr, 0, p);
        write_ret(rets_ptr, 1, l);
        return 0;
    }
    if op == RtOp::OckhamFitBudget as u64 {
        let s = slice_to_str(read_arg(args_ptr, 0), read_arg(args_ptr, 1));
        let (p, l) = alloc_rt_str(ockham::fit_budget(s, read_arg(args_ptr, 2) as usize));
        write_ret(rets_ptr, 0, p);
        write_ret(rets_ptr, 1, l);
        return 0;
    }
    if op == RtOp::OckhamTapePush as u64 {
        let s = slice_to_str(read_arg(args_ptr, 0), read_arg(args_ptr, 1));
        let (p, l) = alloc_rt_str(ockham::tape_push_chunk(s));
        write_ret(rets_ptr, 0, p);
        write_ret(rets_ptr, 1, l);
        return 0;
    }
    if op == RtOp::OckhamStatsJson as u64 {
        let (p, l) = alloc_rt_str(ockham::stats_json());
        write_ret(rets_ptr, 0, p);
        write_ret(rets_ptr, 1, l);
        return 0;
    }
    if op == RtOp::OckhamResetTape as u64 {
        ockham::reset_tape();
        return 0;
    }
    if op == RtOp::AiEnableOckham as u64 {
        return ai::dispatch(op, args_ptr, rets_ptr);
    }
    dispatch_security_plugin(op, args_ptr, rets_ptr)
}
