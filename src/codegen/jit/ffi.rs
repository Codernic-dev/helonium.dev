// SPDX-License-Identifier: Apache-2.0

use crate::rt::{helo_rt_call, helo_rt_exit, helo_rt_stdout_write};

pub fn host_symbol_pointers() -> (u64, u64, u64) {
    let rt_ptr = helo_rt_call as *const () as usize as u64;
    let wr_ptr = helo_rt_stdout_write as *const () as usize as u64;
    let ex_ptr = helo_rt_exit as *const () as usize as u64;
    (rt_ptr, wr_ptr, ex_ptr)
}

union EntryThunk {
    addr: usize,
    entry: extern "C" fn() -> i32,
}

/// # Safety
/// Caller must ensure entry_addr points to valid native executable machine code conforming to C calling convention.
pub unsafe fn execute_jit_entry(entry_addr: usize) -> i32 {
    let thunk = EntryThunk { addr: entry_addr };
    (thunk.entry)()
}

unsafe fn write_blob_header_and_rx(base: usize, alloc_size: usize, blob: &[u8], guarded: bool) -> Result<usize, String> {
    let mem = if guarded { base + JIT_GUARD_PAGE } else { base };
    std::ptr::copy_nonoverlapping(blob.as_ptr(), mem as *mut u8, blob.len());
    let (rt_ptr, wr_ptr, ex_ptr) = host_symbol_pointers();
    std::ptr::copy_nonoverlapping(rt_ptr.to_le_bytes().as_ptr(), mem as *mut u8, 8);
    std::ptr::copy_nonoverlapping(wr_ptr.to_le_bytes().as_ptr(), (mem + 8) as *mut u8, 8);
    std::ptr::copy_nonoverlapping(ex_ptr.to_le_bytes().as_ptr(), (mem + 16) as *mut u8, 8);
    if guarded {
        protect_none_pages(base, JIT_GUARD_PAGE)?;
        protect_none_pages(mem + alloc_size, JIT_GUARD_PAGE)?;
    }
    protect_rx_pages(mem, alloc_size)?;
    Ok(mem)
}

/// # Safety
/// Caller must ensure blob contains valid native machine code and entry_off is within bounds.
pub unsafe fn execute_hosted_raw(blob: &[u8], entry_off: usize) -> Result<i32, String> {
    let alloc_size = (blob.len() + 0x3fff) & !0x3fff;
    let mem = alloc_rw_pages(alloc_size)?;
    if let Err(e) = write_blob_header_and_rx(mem, alloc_size, blob, false) {
        free_jit_pages(mem, alloc_size);
        return Err(e);
    }
    let res = execute_jit_entry(mem + entry_off);
    free_jit_pages(mem, alloc_size);
    Ok(res)
}

pub(crate) fn execute_verified_blob(blob: &[u8]) -> Result<i32, String> {
    // SAFETY: Caller is crate-internal verified compiler/capsule pipeline (`pub(crate)` only).
    unsafe { execute_hosted_module(blob) }
}

/// # Safety
/// Caller must ensure `blob` contains valid Helonium-emitted native machine code for the host target.
pub unsafe fn execute_hosted_module(blob: &[u8]) -> Result<i32, String> {
    let _watchdog = crate::sys_limits::MemoryWatchdog::start_for_host();
    let mapped = MappedJitModule::map_blob(blob)?;
    Ok(mapped.execute())
}

pub const JIT_GUARD_PAGE: usize = 0x4000;

pub struct MappedJitModule {
    base_addr: usize,
    total_size: usize,
    addr: usize,
    size: usize,
    entry_off: usize,
}

unsafe impl Send for MappedJitModule {}
unsafe impl Sync for MappedJitModule {}

impl MappedJitModule {
    pub(crate) fn map_verified_blob(blob: &[u8]) -> Result<Self, String> {
        // SAFETY: Caller is crate-internal verified compiler/capsule pipeline (`pub(crate)` only).
        unsafe { Self::map_blob(blob) }
    }

    /// # Safety
    /// Caller must ensure `blob` contains valid Helonium-emitted native machine code matching the host ABI.
    pub unsafe fn map_blob(blob: &[u8]) -> Result<Self, String> {
        if blob.len() < 40 { return Err("corrupt hosted native module (< 40 bytes)".into()); }
        let entry_off = u64::from_le_bytes(blob[24..32].try_into().unwrap()) as usize;
        if entry_off >= blob.len() { return Err("corrupt hosted native module: entry offset out of bounds".into()); }
        let alloc_size = (blob.len() + 0x3fff) & !0x3fff;
        let total_size = JIT_GUARD_PAGE + alloc_size + JIT_GUARD_PAGE;
        let base = alloc_rw_pages(total_size)?;
        match write_blob_header_and_rx(base, alloc_size, blob, true) {
            Ok(mem) => Ok(Self { base_addr: base, total_size, addr: mem, size: alloc_size, entry_off }),
            Err(e) => { free_jit_pages(base, total_size); Err(e) }
        }
    }

    pub fn guard_layout(&self) -> (usize, usize, usize) { (self.base_addr, self.addr, self.addr + self.size) }

    /// Executes the mapped JIT module under `HostExecGuard`.
    pub fn execute(&self) -> i32 {
        let _guard = super::HostExecGuard::enter();
        if crate::rt::plugin_sandbox::is_sandbox_active() {
            return crate::rt::trap_jmp::call_jit_fn0_trapped(self.addr + self.entry_off);
        }
        unsafe { execute_jit_entry(self.addr + self.entry_off) }
    }
}

impl Drop for MappedJitModule {
    fn drop(&mut self) {
        if self.base_addr != 0 && self.total_size != 0 {
            unsafe { free_jit_pages(self.base_addr, self.total_size); }
        }
    }
}

#[cfg(unix)]
/// # Safety
/// Caller must ensure size is page-aligned and greater than zero.
pub unsafe fn alloc_rw_pages(size: usize) -> Result<usize, String> {
    extern "C" {
        fn mmap(addr: usize, len: usize, prot: i32, flags: i32, fd: i32, offset: i64) -> usize;
    }
    const PROT_READ_WRITE: i32 = 0x01 | 0x02;
    const MAP_PRIVATE: i32 = 0x0002;
    #[cfg(target_os = "macos")]
    const MAP_ANON: i32 = 0x1000;
    #[cfg(not(target_os = "macos"))]
    const MAP_ANON: i32 = 0x0020;

    let p = mmap(0, size, PROT_READ_WRITE, MAP_PRIVATE | MAP_ANON, -1, 0);
    if p == usize::MAX {
        return Err("mmap(RW) failed while loading native Helonium module".to_string());
    }
    Ok(p)
}

#[cfg(unix)]
unsafe fn protect_pages(addr: usize, size: usize, prot: i32, icache: bool) -> Result<(), String> {
    extern "C" { fn mprotect(addr: usize, len: usize, prot: i32) -> i32; }
    #[cfg(all(target_os = "macos", target_arch = "aarch64"))]
    extern "C" { fn sys_icache_invalidate(start: usize, len: usize); }
    if mprotect(addr, size, prot) != 0 {
        return Err("mprotect failed while configuring native Helonium module".to_string());
    }
    #[cfg(all(target_os = "macos", target_arch = "aarch64"))]
    if icache { sys_icache_invalidate(addr, size); }
    let _ = icache;
    Ok(())
}

#[cfg(unix)]
/// # Safety
/// Caller must ensure addr is a valid mapped buffer of at least size bytes.
pub unsafe fn protect_rx_pages(addr: usize, size: usize) -> Result<(), String> {
    protect_pages(addr, size, 0x01 | 0x04, true)
}

#[cfg(unix)]
/// # Safety
/// Marks leading/trailing JIT guard pages unreadable/unwritable/non-exec.
pub unsafe fn protect_none_pages(addr: usize, size: usize) -> Result<(), String> {
    protect_pages(addr, size, 0x00, false)
}

#[cfg(unix)]
/// # Safety
/// Caller must ensure addr and size came from `alloc_rw_pages(size)`.
pub unsafe fn free_jit_pages(addr: usize, size: usize) {
    extern "C" { fn munmap(addr: usize, len: usize) -> i32; }
    let _ = munmap(addr, size);
}

#[cfg(windows)]
/// # Safety
/// Caller must ensure size is page-aligned and greater than zero.
pub unsafe fn alloc_rw_pages(size: usize) -> Result<usize, String> {
    extern "system" { fn VirtualAlloc(lpAddress: usize, dwSize: usize, flAlloc: u32, flProtect: u32) -> usize; }
    let p = VirtualAlloc(0, size, 0x3000, 0x04);
    if p == 0 { return Err("VirtualAlloc(RW) failed".to_string()); }
    Ok(p)
}

#[cfg(windows)]
/// # Safety
/// Caller must ensure addr is a valid allocated memory region of at least size bytes.
pub unsafe fn protect_rx_pages(addr: usize, size: usize) -> Result<(), String> {
    extern "system" { fn VirtualProtect(lpAddress: usize, dwSize: usize, flNewProtect: u32, lpflOld: &mut u32) -> i32; }
    let mut old = 0u32;
    if VirtualProtect(addr, size, 0x20, &mut old) == 0 { return Err("VirtualProtect(RX) failed".to_string()); }
    Ok(())
}

#[cfg(windows)]
/// # Safety
/// Marks JIT guard pages unreadable on Windows.
pub unsafe fn protect_none_pages(addr: usize, size: usize) -> Result<(), String> {
    extern "system" { fn VirtualProtect(lpAddress: usize, dwSize: usize, flNewProtect: u32, lpflOld: &mut u32) -> i32; }
    let mut old = 0u32;
    if VirtualProtect(addr, size, 0x01, &mut old) == 0 { return Err("VirtualProtect(NOACCESS) failed".to_string()); }
    Ok(())
}

#[cfg(windows)]
/// # Safety
/// Caller must ensure addr came from `alloc_rw_pages`.
pub unsafe fn free_jit_pages(addr: usize, _size: usize) {
    extern "system" { fn VirtualFree(lpAddress: usize, dwSize: usize, dwFreeType: u32) -> i32; }
    let _ = VirtualFree(addr, 0, 0x8000);
}
