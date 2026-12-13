// SPDX-License-Identifier: Apache-2.0

use crate::rt::plugin_rt::{get_plugin_entry, DEFAULT_MAX_BYTES, DEFAULT_MAX_TICKS};
use crate::rt::plugin_sandbox::SandboxGuard;

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum PluginTrap {
    OutOfFuel,
    OutOfMemory,
    CapDenied(u32),
    GuestExit(i32),
}

impl PluginTrap {
    pub fn message(&self) -> String {
        match self {
            Self::OutOfFuel => "OutOfFuel: plugin exceeded tick budget".to_string(),
            Self::OutOfMemory => "OutOfMemory: plugin exceeded memory budget".to_string(),
            Self::CapDenied(op) => format!("CapDenied: runtime op {op} denied by sandbox"),
            Self::GuestExit(code) => format!("GuestExit: plugin exited with code {code}"),
        }
    }
}

pub fn call_plugin_bytes(handle: u64, method: &str, payload_handle: u64) -> u64 {
    call_plugin_bounded(handle, method, payload_handle, DEFAULT_MAX_TICKS, DEFAULT_MAX_BYTES)
}

pub fn call_plugin_bounded(
    handle: u64,
    method: &str,
    payload_handle: u64,
    max_ticks: i64,
    max_bytes: i64,
) -> u64 {
    let Some((mapped, cap_mask)) = get_plugin_entry(handle) else {
        return 0;
    };
    let mem_cap = (max_bytes.max(0)) as usize;
    let ticks = max_ticks.max(0);
    let guard = SandboxGuard::enter(
        cap_mask,
        ticks,
        mem_cap,
        method.to_string(),
        0,
        0,
        payload_handle,
    );
    let _ = mapped.execute();
    let outcome = guard.finish();
    if outcome.trapped.is_some() {
        return 0;
    }
    outcome.ret_bytes_handle.unwrap_or(0)
}
