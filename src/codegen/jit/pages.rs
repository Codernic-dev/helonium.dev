// SPDX-License-Identifier: Apache-2.0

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
    if mprotect(addr, size, prot) != 0 {
        return Err("mprotect failed while configuring native Helonium module".to_string());
    }
    #[cfg(all(target_os = "macos", target_arch = "aarch64"))]
    if icache {
        sys_icache_invalidate(addr, size);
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
    extern "system" {
        fn VirtualProtect(lpAddress: usize, dwSize: usize, flNewProtect: u32, lpflOld: &mut u32) -> i32;
        fn GetCurrentProcess() -> isize;
        fn FlushInstructionCache(hProcess: isize, lpBaseAddress: usize, dwSize: usize) -> i32;
    }
    let mut old = 0u32;
    if VirtualProtect(addr, size, 0x20, &mut old) == 0 {
        return Err("VirtualProtect(RX) failed".to_string());
    }
    if FlushInstructionCache(GetCurrentProcess(), addr, size) == 0 {
        return Err("FlushInstructionCache failed".to_string());
    }
    Ok(())
}

#[cfg(windows)]
/// # Safety
/// Marks JIT guard pages unreadable on Windows.
pub unsafe fn protect_none_pages(addr: usize, size: usize) -> Result<(), String> {
    extern "system" {
        fn VirtualProtect(lpAddress: usize, dwSize: usize, flNewProtect: u32, lpflOld: &mut u32) -> i32;
    }
    let mut old = 0u32;
    if VirtualProtect(addr, size, 0x01, &mut old) == 0 {
        return Err("VirtualProtect(NOACCESS) failed".to_string());
    }
    Ok(())
}

#[cfg(windows)]
/// # Safety
/// Caller must ensure addr came from `alloc_rw_pages`.
pub unsafe fn free_jit_pages(addr: usize, _size: usize) {
    extern "system" {
        fn VirtualFree(lpAddress: usize, dwSize: usize, dwFreeType: u32) -> i32;
    }
    let _ = VirtualFree(addr, 0, 0x8000);
}
