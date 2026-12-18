// SPDX-License-Identifier: Apache-2.0

#[no_mangle]
/// # Safety
/// Invoked by native code with op and slot addresses.
pub unsafe extern "C" fn helo_rt_call(op: u64, args: usize, rets: usize) -> u64 {
    if !crate::rt::plugin_sandbox::has_any_sandbox() {
        match op {
            10..=19 => { crate::rt::receipt::record_rt_op(op as u32); return crate::rt::dispatch_core::dispatch_core_vecs(op, args, rets); }
            170..=189 => { crate::rt::receipt::record_rt_op(op as u32); return crate::rt::bytes_rt::dispatch(op, args, rets); }
            390..=415 => { crate::rt::receipt::record_rt_op(op as u32); return crate::rt::math_rt::dispatch(op, args); }
            _ => {}
        }
    }
    let exempt = op == crate::rt::RtOp::PluginFuelTick as u64
        || op == crate::rt::RtOp::PluginLastTrap as u64
        || op == crate::rt::RtOp::PluginGuestExit as u64;
    if crate::rt::plugin_sandbox::is_trapped() && !exempt { return 0; }
    if !exempt && crate::rt::plugin_sandbox::tick_fuel(1) == 0 { return 0; }
    let mask = crate::rt::get_allowed_rt_mask();
    if mask != u32::MAX && !crate::rt::ops::is_op_allowed_by_mask(op as u32, mask) {
        crate::rt::plugin_sandbox::record_trap(crate::rt::plugin_sandbox::PluginTrap::CapDenied(op as u32));
        return 0;
    }
    if crate::rt::plugin_sandbox::is_pure_sandbox() && matches!(op, 20..=25) {
        crate::rt::plugin_sandbox::record_trap(crate::rt::plugin_sandbox::PluginTrap::CapDenied(op as u32));
        return 0;
    }
    crate::rt::receipt::record_rt_op(op as u32);
    let ret = crate::rt::dispatch_op(op, args, rets);
    if !exempt && crate::rt::plugin_sandbox::is_trapped() { 0 } else { ret }
}

/// # Safety
/// Reads 64-bit slot value from address.
pub fn read_arg(args_ptr: usize, idx: usize) -> u64 {
    let Some(addr) = idx.checked_mul(8).and_then(|off| args_ptr.checked_add(off)) else { return 0; };
    if args_ptr == 0 || !addr.is_multiple_of(std::mem::align_of::<u64>()) { return 0; }
    unsafe { std::ptr::NonNull::new(addr as _).map(|p: std::ptr::NonNull<u64>| *p.as_ref()).unwrap_or(0) }
}

/// # Safety
/// Writes 64-bit slot value to address.
pub fn write_ret(rets_ptr: usize, idx: usize, val: u64) {
    let Some(addr) = idx.checked_mul(8).and_then(|off| rets_ptr.checked_add(off)) else { return; };
    if rets_ptr == 0 || !addr.is_multiple_of(std::mem::align_of::<u64>()) { return; }
    unsafe {
        if let Some(mut p) = std::ptr::NonNull::new(addr as _) {
            *p.as_mut() = val;
        }
    }
}

#[repr(C)]
union SliceRef<'a> { raw: (usize, usize), slice: &'a [u8] }

/// # Safety
/// Reads string slice from address and length.
pub fn slice_to_str<'a>(ptr: u64, len: u64) -> &'a str {
    if len == 0 || ptr == 0 {
        return "";
    }
    let u = SliceRef { raw: (ptr as usize, len as usize) };
    unsafe { std::str::from_utf8(u.slice).unwrap_or_default() }
}

static SUPPRESS_JIT_STDOUT: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);

pub fn set_suppress_jit_stdout(suppress: bool) {
    SUPPRESS_JIT_STDOUT.store(suppress, std::sync::atomic::Ordering::Relaxed);
}

#[no_mangle]
/// # Safety
/// Writes raw slice of bytes from JIT memory to stdout safely.
pub unsafe extern "C" fn helo_rt_stdout_write(ptr: usize, len: usize) {
    if len == 0
        || ptr == 0
        || SUPPRESS_JIT_STDOUT.load(std::sync::atomic::Ordering::Relaxed)
        || crate::rt::plugin_sandbox::is_pure_sandbox()
    {
        return;
    }
    use std::io::Write;
    let u = SliceRef { raw: (ptr, len) };
    let mut out = std::io::stdout().lock();
    let _ = out.write_all(u.slice);
    let _ = out.flush();
}

#[repr(C)]
union JitFn0Union { raw: usize, call: extern "C" fn() -> i64 }

#[repr(C)]
union TrampolineUnion { raw: usize, call: extern "C" fn(usize, usize, usize) -> u64 }

/// # Safety
/// Reads byte vector from JIT memory address and length.
pub fn read_jit_bytes(addr: u64, len: u64) -> Vec<u8> {
    if addr == 0 || len == 0 { return Vec::new(); }
    let u = SliceRef { raw: (addr as usize, len as usize) };
    unsafe { u.slice.to_vec() }
}

/// # Safety
/// Invokes a 0-argument JIT compiled function entry point.
pub fn call_jit_fn0(entry_addr: usize) -> i64 {
    if entry_addr == 0 { return -1; }
    let u = JitFn0Union { raw: entry_addr };
    unsafe { (u.call)() }
}

/// # Safety
/// Invokes JIT native task trampoline with function pointer and argument buffers.
pub fn call_task_trampoline(tramp_addr: usize, fn_addr: usize, args: &[u64], pair_out: &mut [u64; 4]) -> u64 {
    if tramp_addr == 0 || fn_addr == 0 { return 0; }
    let u = TrampolineUnion { raw: tramp_addr };
    unsafe { (u.call)(fn_addr, args.as_ptr() as usize, pair_out.as_mut_ptr() as usize) }
}

#[cfg(unix)]
extern "C" {
    fn dlsym(handle: usize, symbol: usize) -> usize;
}

#[cfg(target_os = "macos")] const RTLD_DEFAULT: usize = -2isize as usize;
#[cfg(not(target_os = "macos"))] const RTLD_DEFAULT: usize = 0;

std::thread_local! { static DL_HANDLE: std::cell::Cell<usize> = const { std::cell::Cell::new(RTLD_DEFAULT) }; }
struct DlScope(usize);
impl Drop for DlScope { fn drop(&mut self) { DL_HANDLE.with(|c| c.set(self.0)); } }

#[cfg(unix)]
/// # Safety
/// Resolves a dynamic symbol via dlsym.
pub unsafe fn resolve_symbol(sym_name: &str) -> Result<usize, String> {
    if sym_name.is_empty() || sym_name.as_bytes().contains(&0) {
        return Err(format!("invalid symbol name: {}", sym_name));
    }
    let mut c_str = Vec::with_capacity(sym_name.len() + 2);
    c_str.extend_from_slice(sym_name.as_bytes());
    c_str.push(0);
    let scope = DL_HANDLE.with(|c| c.get());
    let mut ptr = dlsym(scope, c_str.as_ptr() as usize);
    if ptr == 0 && !sym_name.starts_with('_') {
        c_str.insert(0, b'_');
        ptr = dlsym(scope, c_str.as_ptr() as usize);
    }
    if ptr == 0 { Err(format!("symbol not found: {sym_name}")) } else { Ok(ptr) }
}

/// # Safety
/// Resolves a host runtime symbol address; unsupported on non-Unix targets.
#[cfg(not(unix))]
pub unsafe fn resolve_symbol(_sym_name: &str) -> Result<usize, String> {
    Err("dynamic symbols unsupported on non-unix".to_string())
}

#[repr(C)] union Fn0Union { raw: usize, call: extern "C" fn() -> u64 }
#[repr(C)] union Fn1Union { raw: usize, call: extern "C" fn(u64) -> u64 }
#[repr(C)] union Fn2Union { raw: usize, call: extern "C" fn(u64, u64) -> u64 }
#[repr(C)] union Fn3Union { raw: usize, call: extern "C" fn(u64, u64, u64) -> u64 }
#[repr(C)] union Fn4Union { raw: usize, call: extern "C" fn(u64, u64, u64, u64) -> u64 }
#[repr(C)] union Fn5Union { raw: usize, call: extern "C" fn(u64, u64, u64, u64, u64) -> u64 }

pub fn call_extern_c_in_handle(handle: usize, sym_name: &str, args: &[u64]) -> Result<u64, String> {
    let target = if handle == 0 { RTLD_DEFAULT } else { handle };
    let prev = DL_HANDLE.with(|c| c.replace(target));
    let _guard = DlScope(prev);
    call_extern_c_i64(sym_name, args)
}

/// # Safety
/// Invokes a resolved extern "C" function with up to 4 arguments.
pub fn call_extern_c_i64(sym_name: &str, args: &[u64]) -> Result<u64, String> {
    let ptr = unsafe { resolve_symbol(sym_name)? };
    let res = unsafe { match args.len() {
        0 => (Fn0Union { raw: ptr }.call)(),
        1 => (Fn1Union { raw: ptr }.call)(args[0]),
        2 => (Fn2Union { raw: ptr }.call)(args[0], args[1]),
        3 => (Fn3Union { raw: ptr }.call)(args[0], args[1], args[2]),
        4 => (Fn4Union { raw: ptr }.call)(args[0], args[1], args[2], args[3]),
        5 => (Fn5Union { raw: ptr }.call)(args[0], args[1], args[2], args[3], args[4]),
        n => return Err(format!("unsupported FFI argument count ({})", n)),
    }};
    Ok(res)
}

#[no_mangle]
pub extern "C" fn helo_rt_exit(code: i64) {
    if crate::rt::plugin_sandbox::is_sandbox_active() {
        crate::rt::plugin_sandbox::record_trap(
            crate::rt::plugin_sandbox::PluginTrap::GuestExit(code as i32),
        );
        crate::rt::trap_jmp::trap_longjmp();
        return;
    }
    std::process::exit(code as i32)
}
