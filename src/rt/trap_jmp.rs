// SPDX-License-Identifier: Apache-2.0

#[cfg(any(unix, all(windows, target_arch = "x86_64")))]
use std::cell::Cell;

#[cfg(any(unix, all(windows, target_arch = "x86_64")))]
#[repr(C, align(16))]
struct JmpBuf([u64; 48]);

#[cfg(any(unix, all(windows, target_arch = "x86_64")))]
thread_local! {
    static TRAP_JMP: Cell<*mut u64> = const { Cell::new(std::ptr::null_mut()) };
}

#[cfg(any(unix, all(windows, target_arch = "x86_64")))]
struct JmpGuard(*mut u64);
#[cfg(any(unix, all(windows, target_arch = "x86_64")))]
impl Drop for JmpGuard {
    fn drop(&mut self) { TRAP_JMP.with(|c| c.set(self.0)); }
}

#[cfg(unix)]
extern "C" {
    fn _setjmp(env: *mut u64) -> i32;
    fn _longjmp(env: *mut u64, val: i32) -> !;
}

#[cfg(all(windows, target_arch = "x86_64"))]
extern "C" {
    // Passing frame = null disables RtlUnwindEx SEH stack walking across JIT frames lacking .pdata.
    fn _setjmp(env: *mut u64, frame: *mut u8) -> i32;
    #[link_name = "longjmp"]
    fn _longjmp(env: *mut u64, val: i32) -> !;
}

#[cfg(any(unix, all(windows, target_arch = "x86_64")))]
union EntryThunk {
    addr: usize,
    entry: extern "C" fn() -> i64,
}

#[inline(never)]
#[cfg(any(unix, all(windows, target_arch = "x86_64")))]
extern "C" fn raw_trampoline(entry: usize, buf: *mut u64) -> i32 {
    unsafe {
        #[cfg(unix)]
        let jumped = _setjmp(buf);
        #[cfg(all(windows, target_arch = "x86_64"))]
        let jumped = _setjmp(buf, std::ptr::null_mut());
        if jumped == 0 {
            let thunk = EntryThunk { addr: entry };
            (thunk.entry)() as i32
        } else { i32::MIN }
    }
}

pub fn call_jit_fn0_trapped(entry: usize) -> i32 {
    if entry == 0 { return -1; }
    #[cfg(any(unix, all(windows, target_arch = "x86_64")))]
    {
        let mut buf = JmpBuf([0u64; 48]);
        let buf_ptr = buf.0.as_mut_ptr();
        let prev = TRAP_JMP.with(|c| { let p = c.get(); c.set(buf_ptr); p });
        let _g = JmpGuard(prev);
        raw_trampoline(entry, buf_ptr)
    }
    #[cfg(not(any(unix, all(windows, target_arch = "x86_64"))))]
    { crate::rt::ffi::call_jit_fn0(entry) as i32 }
}

pub fn trap_longjmp() {
    #[cfg(any(unix, all(windows, target_arch = "x86_64")))]
    {
        let ptr = TRAP_JMP.with(|c| c.get());
        if !ptr.is_null() { unsafe { _longjmp(ptr, 1) } }
    }
}
