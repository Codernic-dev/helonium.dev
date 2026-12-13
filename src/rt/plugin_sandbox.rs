// SPDX-License-Identifier: Apache-2.0

use std::cell::RefCell;
use std::sync::atomic::{AtomicU64, AtomicUsize, Ordering};

pub use crate::rt::plugin_abi::PluginTrap;

struct SandboxFrame {
    prev_cap_mask: u32,
    is_pure: bool,
    fuel_remaining: i64,
    mem_used: usize,
    mem_limit: usize,
    epoch: u64,
    trapped: Option<PluginTrap>,
    input_bytes_handle: u64,
    ret_bytes_handle: Option<u64>,
    args_method: String,
    args_a0: i64,
    args_a1: i64,
    ret_i64: Option<i64>,
}

pub struct SandboxOutcome {
    pub trapped: Option<PluginTrap>,
    pub ret_i64: Option<i64>,
    pub ret_bytes_handle: Option<u64>,
}

static NEXT_EPOCH: AtomicU64 = AtomicU64::new(1);
static ACTIVE_SANDBOX_COUNT: AtomicUsize = AtomicUsize::new(0);
#[inline(always)]
pub fn has_any_sandbox() -> bool { ACTIVE_SANDBOX_COUNT.load(Ordering::Relaxed) != 0 }

thread_local! {
    static SANDBOX_STACK: RefCell<Vec<SandboxFrame>> = const { RefCell::new(Vec::new()) };
    static LAST_TRAP: RefCell<String> = const { RefCell::new(String::new()) };
}

pub struct SandboxGuard {
    epoch: u64,
    parent_epoch: u64,
    finished: bool,
}

impl SandboxGuard {
    pub fn enter(cap_mask: u32, max_ticks: i64, max_bytes: usize, method: String, a0: i64, a1: i64, input_bytes_handle: u64) -> Self {
        let prev_cap_mask = crate::rt::get_allowed_rt_mask();
        let eff_caps = prev_cap_mask & cap_mask;
        crate::rt::set_allowed_rt_mask(eff_caps);
        ACTIVE_SANDBOX_COUNT.fetch_add(1, Ordering::Relaxed);
        let epoch = NEXT_EPOCH.fetch_add(1, Ordering::Relaxed);
        let parent_epoch = SANDBOX_STACK.with(|s| {
            let mut st = s.borrow_mut();
            let p = st.last().map_or(0, |f| f.epoch);
            if p == 0 {
                LAST_TRAP.with(|t| t.borrow_mut().clear());
            }
            st.push(SandboxFrame {
                prev_cap_mask, is_pure: eff_caps == 0,
                fuel_remaining: max_ticks, mem_used: 0, mem_limit: max_bytes,
                epoch, trapped: None, input_bytes_handle, ret_bytes_handle: None,
                args_method: method, args_a0: a0, args_a1: a1, ret_i64: None,
            });
            p
        });
        Self { epoch, parent_epoch, finished: false }
    }

    pub fn finish(mut self) -> SandboxOutcome {
        self.finished = true;
        pop_and_cleanup(self.epoch, self.parent_epoch)
    }
}

impl Drop for SandboxGuard {
    fn drop(&mut self) {
        if !self.finished {
            let _ = pop_and_cleanup(self.epoch, self.parent_epoch);
        }
    }
}

fn pop_and_cleanup(epoch: u64, parent_epoch: u64) -> SandboxOutcome {
    let frame = SANDBOX_STACK.with(|s| s.borrow_mut().pop());
    let Some(f) = frame else {
        return SandboxOutcome { trapped: None, ret_i64: None, ret_bytes_handle: None };
    };
    ACTIVE_SANDBOX_COUNT.fetch_sub(1, Ordering::Relaxed);
    crate::rt::set_allowed_rt_mask(f.prev_cap_mask);
    if let Some(ref trap) = f.trapped { LAST_TRAP.with(|t| *t.borrow_mut() = trap.message()); }
    let ret_bytes_handle = if f.trapped.is_none() {
        if let Some(h) = f.ret_bytes_handle {
            crate::rt::bytes_store::promote_epoch(h, epoch, parent_epoch); Some(h)
        } else { None }
    } else { None };
    crate::rt::bytes_store::reclaim_epoch(epoch);
    SandboxOutcome { trapped: f.trapped, ret_i64: f.ret_i64, ret_bytes_handle }
}

pub fn is_sandbox_active() -> bool {
    if !has_any_sandbox() { return false; }
    SANDBOX_STACK.with(|s| !s.borrow().is_empty())
}

pub fn is_pure_sandbox() -> bool {
    if !has_any_sandbox() { return false; }
    SANDBOX_STACK.with(|s| s.borrow().last().is_some_and(|f| f.is_pure))
}

pub fn is_trapped() -> bool {
    if !has_any_sandbox() { return false; }
    SANDBOX_STACK.with(|s| s.borrow().last().is_some_and(|f| f.trapped.is_some()))
}

pub fn current_epoch() -> u64 {
    if !has_any_sandbox() { return 0; }
    SANDBOX_STACK.with(|s| s.borrow().last().map_or(0, |f| f.epoch))
}

pub fn tick_fuel(cost: i64) -> u64 {
    if !has_any_sandbox() { return 1; }
    SANDBOX_STACK.with(|s| {
        let mut st = s.borrow_mut();
        let Some(f) = st.last_mut() else { return 1; };
        if f.trapped.is_some() { return 0; }
        f.fuel_remaining -= cost.max(0);
        if f.fuel_remaining < 0 { f.trapped = Some(PluginTrap::OutOfFuel); 0 } else { 1 }
    })
}

pub fn charge_memory(bytes: usize) -> bool {
    if !has_any_sandbox() { return true; }
    SANDBOX_STACK.with(|s| {
        let mut st = s.borrow_mut();
        let Some(f) = st.last_mut() else { return true; };
        if f.trapped.is_some() { return false; }
        let next = f.mem_used.saturating_add(bytes);
        if next > f.mem_limit { f.trapped = Some(PluginTrap::OutOfMemory); false } else { f.mem_used = next; true }
    })
}

pub fn record_trap(trap: PluginTrap) {
    SANDBOX_STACK.with(|s| {
        let mut st = s.borrow_mut();
        if let Some(f) = st.last_mut() {
            if f.trapped.is_none() {
                f.trapped = Some(trap);
            }
        }
    });
}

pub fn set_last_trap(msg: String) {
    LAST_TRAP.with(|t| *t.borrow_mut() = msg);
}

pub fn last_trap() -> String { LAST_TRAP.with(|t| t.borrow().clone()) }

pub fn get_args() -> (String, i64, i64) {
    SANDBOX_STACK.with(|s| {
        s.borrow().last().map(|f| (f.args_method.clone(), f.args_a0, f.args_a1)).unwrap_or_default()
    })
}

pub fn set_ret_i64(val: i64) {
    SANDBOX_STACK.with(|s| {
        if let Some(f) = s.borrow_mut().last_mut() { f.ret_i64 = Some(val); }
    });
}

pub fn get_input_bytes_handle() -> u64 {
    SANDBOX_STACK.with(|s| s.borrow().last().map_or(0, |f| f.input_bytes_handle))
}

pub fn set_ret_bytes_handle(h: u64) {
    SANDBOX_STACK.with(|s| {
        if let Some(f) = s.borrow_mut().last_mut() { f.ret_bytes_handle = Some(h); }
    });
}
