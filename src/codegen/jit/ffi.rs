// SPDX-License-Identifier: Apache-2.0

pub use super::pages::{alloc_rw_pages, free_jit_pages, protect_none_pages, protect_rx_pages};
use crate::rt::{helo_rt_call, helo_rt_exit, helo_rt_stdout_write};

pub fn host_symbol_pointers() -> (u64, u64, u64) {
    let rt_fn: unsafe extern "C" fn(u64, usize, usize) -> u64 = helo_rt_call;
    let wr_fn: unsafe extern "C" fn(usize, usize) = helo_rt_stdout_write;
    let ex_fn: extern "C" fn(i64) = helo_rt_exit;
    (rt_fn as usize as u64, wr_fn as usize as u64, ex_fn as usize as u64)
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

unsafe fn fill_trap_bytes(addr: usize, len: usize) {
    #[cfg(target_arch = "x86_64")]
    if len > 0 { std::ptr::write_bytes::<u8>(addr as _, 0xcc, len); }
    #[cfg(target_arch = "aarch64")]
    {
        let brk0 = 0xd420_0000u32.to_le_bytes();
        let (start, end) = ((addr + 3) & !3, addr.saturating_add(len));
        for p in (start..end).step_by(4) {
            if p + 4 <= end { std::ptr::copy_nonoverlapping(brk0.as_ptr(), p as _, 4); }
        }
    }
    #[cfg(not(any(target_arch = "x86_64", target_arch = "aarch64")))]
    let _ = (addr, len);
}

unsafe fn write_blob_and_symbols(mem: usize, alloc_size: usize, blob: &[u8]) {
    std::ptr::copy_nonoverlapping(blob.as_ptr(), mem as _, blob.len());
    fill_trap_bytes(mem + blob.len(), alloc_size.saturating_sub(blob.len()));
    let (rt_ptr, wr_ptr, ex_ptr) = host_symbol_pointers();
    std::ptr::copy_nonoverlapping(rt_ptr.to_le_bytes().as_ptr(), mem as _, 8);
    std::ptr::copy_nonoverlapping(wr_ptr.to_le_bytes().as_ptr(), (mem + 8) as _, 8);
    std::ptr::copy_nonoverlapping(ex_ptr.to_le_bytes().as_ptr(), (mem + 16) as _, 8);
}

unsafe fn write_blob_header_and_rx(
    base: usize, guard_size: usize, alloc_size: usize, blob: &[u8],
) -> Result<usize, String> {
    let mem = base + guard_size;
    write_blob_and_symbols(mem, alloc_size, blob);
    protect_none_pages(base, guard_size)?;
    protect_none_pages(mem + alloc_size, guard_size)?;
    protect_rx_pages(mem, alloc_size)?;
    Ok(mem)
}

/// # Safety
/// Caller must ensure `blob` contains valid Helonium-emitted native machine code for the host target.
pub unsafe fn execute_hosted_module(blob: &[u8]) -> Result<i32, String> {
    let _watchdog = crate::sys_limits::MemoryWatchdog::start_for_host();
    let mapped = MappedJitModule::map_blob(blob)?;
    Ok(mapped.execute())
}

pub const JIT_GUARD_PAGE: usize = 0x4000;
pub const JIT_HEADER_BYTES: usize = 40;
pub const MAX_JIT_BLOB_BYTES: usize = 256 * 1024 * 1024;

fn validate_code_offset(blob: &[u8], hdr_off: usize, label: &str, allow_zero: bool) -> Result<usize, String> {
    let mut off_bytes = [0u8; 8];
    off_bytes.copy_from_slice(&blob[hdr_off..hdr_off + 8]);
    let off = usize::try_from(u64::from_le_bytes(off_bytes)).map_err(|_| format!("corrupt hosted native module: {label} offset overflow"))?;
    if allow_zero && off == 0 { return Ok(0); }
    if off < JIT_HEADER_BYTES || off >= blob.len() { return Err(format!("corrupt hosted native module: {label} offset out of bounds")); }
    #[cfg(target_arch = "aarch64")]
    if !off.is_multiple_of(4) || off.saturating_add(4) > blob.len() { return Err(format!("corrupt hosted native module: invalid aarch64 {label} offset")); }
    Ok(off)
}

pub(crate) fn validate_blob_header(blob: &[u8], page_align: usize) -> Result<(usize, usize), String> {
    if blob.starts_with(b"\0asm") { return Err("corrupt hosted native module: WASM bytecode cannot be mapped as native JIT".into()); }
    if blob.starts_with(b"\x7fELF") || blob.starts_with(b"MZ") || blob.starts_with(b"HPLG") || blob.starts_with(b"PK\x03\x04") || blob.starts_with(b"#!")
        || matches!(blob.get(0..4), Some([0xfe, 0xed, 0xfa, 0xce | 0xcf]
            | [0xce | 0xcf, 0xfa, 0xed, 0xfe] | [0xca, 0xfe, 0xba, 0xbe | 0xbf] | [0xbe | 0xbf, 0xba, 0xfe, 0xca]))
    { return Err("corrupt hosted native module: foreign binary format cannot be mapped as native JIT".into()); }
    if blob.len() < JIT_HEADER_BYTES { return Err("corrupt hosted native module (< 40 bytes)".into()); }
    if blob.len() > MAX_JIT_BLOB_BYTES { return Err("corrupt hosted native module: blob exceeds 256 MiB limit".into()); }
    let entry_off = validate_code_offset(blob, 24, "entry", false)?;
    let _tramp_off = validate_code_offset(blob, 32, "trampoline", true)?;
    let mask = page_align.saturating_sub(1);
    let alloc_size = blob.len().checked_add(mask).map(|n| n & !mask)
        .ok_or_else(|| "corrupt hosted native module: size overflow".to_string())?;
    Ok((entry_off, alloc_size))
}

pub struct MappedJitModule {
    base_addr: usize,
    total_size: usize,
    addr: usize,
    size: usize,
    entry_off: usize,
    provenance_hash: [u8; 32],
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
        let guard_size = JIT_GUARD_PAGE.max(super::pages::host_page_size());
        if !guard_size.is_power_of_two() {
            return Err("corrupt hosted native module: non-power-of-two page size".into());
        }
        let (entry_off, alloc_size) = validate_blob_header(blob, guard_size)?;
        let provenance_hash = crate::blake3::hash_bytes(blob);
        let total_size = guard_size
            .checked_add(alloc_size)
            .and_then(|n| n.checked_add(guard_size))
            .ok_or_else(|| "corrupt hosted native module: guard layout overflow".to_string())?;
        let base = alloc_rw_pages(total_size)?;
        match write_blob_header_and_rx(base, guard_size, alloc_size, blob) {
            Ok(mem) => Ok(Self { base_addr: base, total_size, addr: mem, size: alloc_size, entry_off, provenance_hash }),
            Err(e) => {
                free_jit_pages(base, total_size);
                #[cfg(target_os = "macos")]
                {
                    if let Ok(mapped) = Self::map_blob_macos_jit(guard_size, alloc_size, total_size, entry_off, blob, provenance_hash) {
                        return Ok(mapped);
                    }
                }
                Err(e)
            }
        }
    }

    #[cfg(target_os = "macos")]
    unsafe fn map_blob_macos_jit(
        guard_size: usize, alloc_size: usize, total_size: usize, entry_off: usize,
        blob: &[u8], provenance_hash: [u8; 32],
    ) -> Result<Self, String> {
        let (base, hw_guards) = super::pages::alloc_jit_guarded_rwx_pages(guard_size, alloc_size)?;
        let mem = base + guard_size;
        super::pages::jit_write_protect(false);
        if !hw_guards { fill_trap_bytes(base, guard_size); }
        write_blob_and_symbols(mem, alloc_size, blob);
        if !hw_guards { fill_trap_bytes(mem + alloc_size, guard_size); }
        super::pages::jit_write_protect(true);
        super::pages::invalidate_jit_icache(if hw_guards { mem } else { base }, if hw_guards { alloc_size } else { total_size });
        Ok(Self { base_addr: base, total_size, addr: mem, size: alloc_size, entry_off, provenance_hash })
    }

    pub fn guard_layout(&self) -> (usize, usize, usize) { (self.base_addr, self.addr, self.addr + self.size) }
    pub fn provenance_hash(&self) -> [u8; 32] { self.provenance_hash }
    pub fn verify_provenance(&self, expected: &[u8; 32]) -> bool {
        crate::rt::crypto::constant_time_eq(&self.provenance_hash, expected)
    }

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

#[cfg(all(test, target_os = "macos"))]
mod macos_tests {
    use super::*;
    #[test]
    fn macos_map_jit_fallback_executes_without_prot_none() {
        let (_, vblob) = crate::lib_jit::compile_verified_hosted_jit("fn main() -> i64 { 42 }").unwrap();
        let b = vblob.as_bytes();
        let guard = JIT_GUARD_PAGE.max(super::super::pages::host_page_size());
        let (entry_off, alloc_sz) = validate_blob_header(b, guard).unwrap();
        let total = guard + alloc_sz + guard;
        let mapped = unsafe { MappedJitModule::map_blob_macos_jit(guard, alloc_sz, total, entry_off, b, [0; 32]) }.unwrap();
        assert_eq!(mapped.execute(), 42);
    }
}
