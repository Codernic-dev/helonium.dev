// SPDX-License-Identifier: Apache-2.0

#[cfg(unix)]
pub fn host_page_size() -> usize {
    extern "C" { fn sysconf(name: i32) -> isize; }
    #[cfg(any(target_os = "macos", target_os = "freebsd", target_os = "openbsd", target_os = "netbsd"))]
    const SC_PAGESIZE: i32 = 29;
    #[cfg(not(any(target_os = "macos", target_os = "freebsd", target_os = "openbsd", target_os = "netbsd")))]
    const SC_PAGESIZE: i32 = 30;
    let ps = unsafe { sysconf(SC_PAGESIZE) };
    if ps > 0 { ps as usize } else { 4096 }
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
    extern "C" {
        fn mprotect(addr: usize, len: usize, prot: i32) -> i32;
    }
    #[cfg(all(target_os = "macos", target_arch = "aarch64"))]
    extern "C" {
        fn sys_icache_invalidate(start: usize, len: usize);
    }
    #[cfg(all(unix, not(target_os = "macos"), target_arch = "aarch64"))]
    extern "C" {
        fn __clear_cache(beg: usize, end: usize);
    }
    if mprotect(addr, size, prot) != 0 {
        return Err("mprotect failed while configuring native Helonium module".to_string());
    }
    #[cfg(all(target_os = "macos", target_arch = "aarch64"))]
    if icache {
        sys_icache_invalidate(addr, size);
    }
    #[cfg(all(unix, not(target_os = "macos"), target_arch = "aarch64"))]
    if icache && size > 0 {
        __clear_cache(addr, addr.saturating_add(size));
    }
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
    extern "C" {
        fn munmap(addr: usize, len: usize) -> i32;
    }
    let _ = munmap(addr, size);
}

#[cfg(target_os = "macos")]
/// # Safety
/// Reserves `PROT_NONE` guard pages around a `MAP_JIT` code region via `MAP_FIXED`, falling back to full `MAP_JIT`.
pub unsafe fn alloc_jit_guarded_rwx_pages(guard_size: usize, alloc_size: usize) -> Result<(usize, bool), String> {
    extern "C" { fn mmap(addr: usize, len: usize, prot: i32, flags: i32, fd: i32, offset: i64) -> usize; fn munmap(addr: usize, len: usize) -> i32; }
    let total = guard_size.checked_add(alloc_size).and_then(|n| n.checked_add(guard_size)).ok_or("JIT guard overflow")?;
    let base = mmap(0, total, 0, 0x1002, -1, 0);
    if base != usize::MAX {
        let code = mmap(base + guard_size, alloc_size, 0x07, 0x1812, -1, 0);
        if code == base + guard_size { return Ok((base, true)); }
        let _ = munmap(base, total);
    }
    alloc_jit_rwx_pages(total).map(|p| (p, false))
}

#[cfg(target_os = "macos")]
/// # Safety
/// Caller must ensure size is page-aligned and greater than zero.
pub unsafe fn alloc_jit_rwx_pages(size: usize) -> Result<usize, String> {
    extern "C" { fn mmap(addr: usize, len: usize, prot: i32, flags: i32, fd: i32, offset: i64) -> usize; }
    let p = mmap(0, size, 0x07, 0x1802, -1, 0);
    if p == usize::MAX { return Err("mmap(MAP_JIT) failed while loading native Helonium module".to_string()); }
    Ok(p)
}

#[cfg(target_os = "macos")]
/// # Safety
/// Toggles per-thread MAP_JIT write protection (`false` = writable, `true` = executable) on Apple Silicon.
pub unsafe fn jit_write_protect(enable_exec: bool) {
    #[cfg(target_arch = "aarch64")]
    {
        extern "C" {
            fn pthread_jit_write_protect_np(enabled: i32);
        }
        pthread_jit_write_protect_np(i32::from(enable_exec));
    }
    #[cfg(not(target_arch = "aarch64"))]
    {
        let _ = enable_exec;
    }
}

#[cfg(target_os = "macos")]
/// # Safety
/// Flushes instruction cache for `[addr, addr + size)` after writing JIT code.
pub unsafe fn invalidate_jit_icache(addr: usize, size: usize) {
    #[cfg(target_arch = "aarch64")]
    {
        extern "C" {
            fn sys_icache_invalidate(start: usize, len: usize);
        }
        sys_icache_invalidate(addr, size);
    }
    #[cfg(not(target_arch = "aarch64"))]
    {
        let _ = (addr, size);
    }
}

#[cfg(windows)]
pub fn host_page_size() -> usize { 4096 }

#[cfg(windows)]
/// # Safety
/// Caller must ensure size is page-aligned and greater than zero.
pub unsafe fn alloc_rw_pages(size: usize) -> Result<usize, String> {
    extern "system" {
        fn VirtualAlloc(lpAddress: usize, dwSize: usize, flAlloc: u32, flProtect: u32) -> usize;
    }
    let p = VirtualAlloc(0, size, 0x3000, 0x04);
    if p == 0 {
        return Err("VirtualAlloc(RW) failed".to_string());
    }
    Ok(p)
}

#[cfg(windows)]
/// # Safety
/// Caller must ensure addr is a valid allocated memory region of at least size bytes.
pub unsafe fn protect_rx_pages(addr: usize, size: usize) -> Result<(), String> {
    extern "system" { fn VirtualProtect(lpAddress: usize, dwSize: usize, flNewProtect: u32, lpflOld: &mut u32) -> i32; fn GetCurrentProcess() -> isize; fn FlushInstructionCache(hProcess: isize, lpBaseAddress: usize, dwSize: usize) -> i32; }
    let mut old = 0u32;
    if VirtualProtect(addr, size, 0x20, &mut old) == 0 { return Err("VirtualProtect(RX) failed".to_string()); }
    if FlushInstructionCache(GetCurrentProcess(), addr, size) == 0 { return Err("FlushInstructionCache failed".to_string()); }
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
