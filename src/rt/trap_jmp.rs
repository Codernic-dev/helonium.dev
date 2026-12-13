// SPDX-License-Identifier: Apache-2.0

use std::cell::Cell;

thread_local! {
    static TRAP_JMP: Cell<*mut u64> = const { Cell::new(std::ptr::null_mut()) };
}

struct JmpGuard(*mut u64);
impl Drop for JmpGuard {
    fn drop(&mut self) { TRAP_JMP.with(|c| c.set(self.0)); }
}

#[cfg(unix)]
extern "C" {
    fn _setjmp(env: *mut u64) -> i32;
    fn _longjmp(env: *mut u64, val: i32) -> !;
}

#[inline(never)]
#[cfg(unix)]
extern "C" fn raw_trampoline(entry: usize, buf: *mut u64) -> i32 {
    unsafe {
        if _setjmp(buf) == 0 {
            let f: extern "C" fn() -> i64 = std::mem::transmute(entry);
            f() as i32
        } else { i32::MIN }
    }
}

pub fn call_jit_fn0_trapped(entry: usize) -> i32 {
    if entry == 0 { return -1; }
    #[cfg(unix)]
    {
        let mut buf = [0u64; 32];
        let prev = TRAP_JMP.with(|c| { let p = c.get(); c.set(buf.as_mut_ptr()); p });
        let _g = JmpGuard(prev);
        raw_trampoline(entry, buf.as_mut_ptr())
    }
    #[cfg(not(unix))]
    { crate::rt::ffi::call_jit_fn0(entry) as i32 }
}

pub fn trap_longjmp() {
    #[cfg(unix)]
    {
        let ptr = TRAP_JMP.with(|c| c.get());
        if !ptr.is_null() { unsafe { _longjmp(ptr, 1) } }
    }
}
