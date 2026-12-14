// SPDX-License-Identifier: Apache-2.0

#[cfg(unix)]
use std::ffi::CString;
use std::sync::{Mutex, OnceLock};

use crate::rt::bytes_store::bytes_ptr_len;
use crate::rt::ffi::{read_arg, slice_to_str, write_ret};
use crate::rt::sys_mem::region_ptr_len;
use crate::rt::RtOp;

struct MappedRegion {
    ptr: usize,
    len: usize,
    #[cfg(unix)]
    shm_name: Option<CString>,
}

static MMAPS: OnceLock<Mutex<Vec<Option<MappedRegion>>>> = OnceLock::new();

fn mmaps() -> &'static Mutex<Vec<Option<MappedRegion>>> {
    MMAPS.get_or_init(|| Mutex::new(vec![None]))
}

#[cfg(unix)]
mod posix {
    use std::ffi::c_char;

    #[cfg(target_os = "macos")]
    pub const O_CREAT: i32 = 0x0200;
    #[cfg(not(target_os = "macos"))]
    pub const O_CREAT: i32 = 0x0040;
    pub const O_RDONLY: i32 = 0;
    pub const O_RDWR: i32 = 2;
    pub const PROT_READ: i32 = 1;
    pub const PROT_WRITE: i32 = 2;
    pub const MAP_SHARED: i32 = 1;
    pub const MAP_PRIVATE: i32 = 2;
    pub const SEEK_END: i32 = 2;

    extern "C" {
        pub fn open(path: *const c_char, oflag: i32, ...) -> i32;
        pub fn lseek(fd: i32, offset: i64, whence: i32) -> i64;
        pub fn close(fd: i32) -> i32;
        pub fn mmap(addr: usize, len: usize, prot: i32, flags: i32, fd: i32, off: i64) -> usize;
        pub fn munmap(addr: usize, len: usize) -> i32;
        pub fn shm_open(name: *const c_char, oflag: i32, ...) -> i32;
        pub fn ftruncate(fd: i32, length: i64) -> i32;
        pub fn shm_unlink(name: *const c_char) -> i32;
    }
}

#[cfg(unix)]
fn insert_region(reg: MappedRegion) -> i64 {
    let mut g = mmaps().lock().unwrap_or_else(|e| e.into_inner());
    for (i, slot) in g.iter_mut().enumerate().skip(1) {
        if slot.is_none() {
            *slot = Some(reg);
            return i as i64;
        }
    }
    let id = g.len() as i64;
    g.push(Some(reg));
    id
}

#[cfg(unix)]
pub fn mmap_ro(path: &str) -> i64 {
    let Ok(cpath) = CString::new(path) else { return 0; };
    unsafe {
        let fd = posix::open(cpath.as_ptr(), posix::O_RDONLY, 0u32);
        if fd < 0 { return 0; }
        let len = posix::lseek(fd, 0, posix::SEEK_END);
        if len <= 0 {
            posix::close(fd);
            return 0;
        }
        let ptr = posix::mmap(0, len as usize, posix::PROT_READ, posix::MAP_PRIVATE, fd, 0);
        posix::close(fd);
        if ptr == usize::MAX { return 0; }
        insert_region(MappedRegion { ptr, len: len as usize, shm_name: None })
    }
}

#[cfg(unix)]
pub fn shm_open_or_create(name: &str, size: i64, create: bool) -> i64 {
    if size <= 0 { return 0; }
    let Ok(cname) = CString::new(name) else { return 0; };
    let flags = if create { posix::O_CREAT | posix::O_RDWR } else { posix::O_RDWR };
    unsafe {
        let fd = posix::shm_open(cname.as_ptr(), flags, 0o600u32);
        if fd < 0 { return 0; }
        if create && posix::ftruncate(fd, size) != 0 {
            posix::close(fd);
            return 0;
        }
        let ptr = posix::mmap(
            0, size as usize, posix::PROT_READ | posix::PROT_WRITE, posix::MAP_SHARED, fd, 0,
        );
        posix::close(fd);
        if ptr == usize::MAX { return 0; }
        insert_region(MappedRegion { ptr, len: size as usize, shm_name: Some(cname) })
    }
}

#[cfg(unix)]
pub fn close_region(handle: i64, unlink: bool) -> bool {
    if handle <= 0 { return false; }
    let mut g = mmaps().lock().unwrap_or_else(|e| e.into_inner());
    let Some(slot) = g.get_mut(handle as usize) else { return false; };
    let Some(reg) = slot.take() else { return false; };
    unsafe {
        posix::munmap(reg.ptr, reg.len);
        if unlink {
            if let Some(name) = reg.shm_name {
                posix::shm_unlink(name.as_ptr());
            }
        }
    }
    true
}

#[cfg(not(unix))]
pub fn mmap_ro(_path: &str) -> i64 { 0 }
#[cfg(not(unix))]
pub fn shm_open_or_create(_name: &str, _size: i64, _create: bool) -> i64 { 0 }
#[cfg(not(unix))]
pub fn close_region(_handle: i64, _unlink: bool) -> bool { false }

pub fn region_slice_pair(handle: i64) -> (u64, u64) {
    if handle <= 0 { return (0, 0); }
    let g = mmaps().lock().unwrap_or_else(|e| e.into_inner());
    match g.get(handle as usize).and_then(|s| s.as_ref()) {
        Some(r) => (r.ptr as u64, r.len as u64),
        None => (0, 0),
    }
}

pub fn dispatch(op: u64, args_ptr: usize, rets_ptr: usize) -> u64 {
    let a = |i: usize| read_arg(args_ptr, i);
    let ret_pair = |p: u64, l: u64| { write_ret(rets_ptr, 0, p); write_ret(rets_ptr, 1, l); 0 };
    match op {
        x if x == RtOp::BytesAsSlice as u64 => {
            let (p, l) = bytes_ptr_len(a(1), a(0) as usize);
            ret_pair(p, l)
        }
        x if x == RtOp::SysMmapRo as u64 => mmap_ro(slice_to_str(a(0), a(1))) as u64,
        x if x == RtOp::SysMmapSlice as u64 || x == RtOp::SysShmSlice as u64 => {
            let (p, l) = region_slice_pair(a(0) as i64);
            ret_pair(p, l)
        }
        x if x == RtOp::SysMmapClose as u64 => u64::from(close_region(a(0) as i64, false)),
        x if x == RtOp::SysShmCreate as u64 => shm_open_or_create(slice_to_str(a(0), a(1)), a(2) as i64, true) as u64,
        x if x == RtOp::SysShmOpen as u64 => shm_open_or_create(slice_to_str(a(0), a(1)), a(2) as i64, false) as u64,
        x if x == RtOp::SysShmClose as u64 => u64::from(close_region(a(0) as i64, a(1) != 0)),
        x if x == RtOp::SysRegionSlice as u64 => {
            let (p, l) = region_ptr_len(a(0) as i64);
            ret_pair(p, l)
        }
        x if x == RtOp::SimdTernaryMatVecPar as u64 => {
            super::simd_par::ternary_matvec_par_dispatch(args_ptr, rets_ptr)
        }
        x if x == RtOp::PluginCallIsolated as u64 => {
            super::plugin_os_sandbox::call_plugin_isolated(
                a(0), crate::rt::ffi::slice_to_str(a(1), a(2)), a(3), a(4) as i64, a(5) as i64,
            )
        }
        _ => 0,
    }
}
