// SPDX-License-Identifier: Apache-2.0

pub mod ffi;
pub mod pages;
pub mod stitching;

use std::cell::Cell;
use std::sync::atomic::{AtomicU64, AtomicUsize, Ordering};
use std::sync::{OnceLock, RwLock, RwLockReadGuard, RwLockWriteGuard};

pub use ffi::{MappedJitModule, JIT_GUARD_PAGE};
pub use stitching::{
    emit_hosted_blob, stitch_into_host_template, OVERLAY_MAGIC, SURGICAL_MAGIC,
    SURGICAL_SLOT_CAPACITY,
};

static HOST_ARENA_RWLOCK: OnceLock<RwLock<()>> = OnceLock::new();
static HOST_ACTIVE_EXECS: AtomicUsize = AtomicUsize::new(0);
static NEXT_JIT_EPOCH: AtomicU64 = AtomicU64::new(1 << 32);

thread_local! {
    static HOST_EXEC_DEPTH: Cell<usize> = const { Cell::new(0) };
}

fn arena_rwlock() -> &'static RwLock<()> {
    HOST_ARENA_RWLOCK.get_or_init(|| RwLock::new(()))
}

/// Acquires an exclusive write lock over host ephemeral runtime arenas.
pub fn lock_host_exec() -> RwLockWriteGuard<'static, ()> {
    arena_rwlock().write().unwrap_or_else(|e| e.into_inner())
}

/// Returns current active outermost+nested host JIT execution count.
pub fn active_host_execs() -> usize {
    HOST_ACTIVE_EXECS.load(Ordering::Acquire)
}

pub(super) struct HostExecGuard {
    _read_guard: Option<RwLockReadGuard<'static, ()>>,
    prev_depth: usize,
    jit_epoch: u64,
    prev_epoch: u64,
}

impl HostExecGuard {
    pub(super) fn enter() -> Self {
        let prev_depth = HOST_EXEC_DEPTH.with(|d| { let p = d.get(); d.set(p + 1); p });
        let _read_guard = if prev_depth == 0 {
            Some(arena_rwlock().read().unwrap_or_else(|e| e.into_inner()))
        } else { None };
        let jit_epoch = if prev_depth == 0 { NEXT_JIT_EPOCH.fetch_add(1, Ordering::Relaxed) } else { 0 };
        let prev_epoch = if prev_depth == 0 { crate::rt::store::set_jit_epoch(jit_epoch) } else { 0 };
        HOST_ACTIVE_EXECS.fetch_add(1, Ordering::AcqRel);
        Self { _read_guard, prev_depth, jit_epoch, prev_epoch }
    }
}

impl Drop for HostExecGuard {
    fn drop(&mut self) {
        if self.prev_depth == 0 {
            crate::rt::store::set_jit_epoch(self.prev_epoch);
            if self.jit_epoch != 0 && crate::rt::plugin_sandbox::current_epoch() == 0 {
                crate::rt::store::reclaim_str_and_vec_epoch(self.jit_epoch);
                crate::rt::bytes_store::reclaim_epoch(self.jit_epoch);
            }
        }
        HOST_EXEC_DEPTH.with(|d| d.set(self.prev_depth));
        let rem = HOST_ACTIVE_EXECS.fetch_sub(1, Ordering::AcqRel).saturating_sub(1);
        drop(self._read_guard.take());
        if rem == 0 { try_reclaim_ephemeral_arenas(); }
    }
}

fn try_reclaim_ephemeral_arenas() {
    if crate::rt::plugin_sandbox::current_epoch() != 0 { return; }
    if let Ok(_w) = arena_rwlock().try_write() {
        if HOST_ACTIVE_EXECS.load(Ordering::Acquire) == 0 {
            crate::rt::store::reset_str_and_vec_arenas();
            crate::rt::bytes_store::reset_all_bytes_shards();
            crate::rt::containers::reset_all_slabs();
        }
    }
}

/// Opaque IR module produced exclusively by the verified Helonium compiler pipeline.
/// Cannot be constructed or mutated outside the crate.
pub struct VerifiedIr(crate::ir::IrModule);

impl VerifiedIr {
    pub(crate) fn from_checked(ir: crate::ir::IrModule) -> Self { Self(ir) }
    pub fn ir(&self) -> &crate::ir::IrModule { &self.0 }
}

/// Opaque native JIT blob emitted directly by the Helonium compiler pipeline.
/// Cannot be constructed outside the crate from arbitrary bytes.
#[derive(Clone)]
pub struct VerifiedJitBlob {
    bytes: Vec<u8>,
    from_auth_cache: bool,
}

impl VerifiedJitBlob {
    pub fn as_bytes(&self) -> &[u8] { &self.bytes }
    pub fn is_from_authenticated_cache(&self) -> bool { self.from_auth_cache }
}

pub fn emit_verified_hosted_blob(ir: &VerifiedIr, target: crate::codegen::Target) -> Result<VerifiedJitBlob, String> {
    crate::ir::verify::verify_ir_module(&ir.0)?;
    emit_hosted_blob(&ir.0, target).map(|bytes| VerifiedJitBlob { bytes, from_auth_cache: false })
}

pub(crate) fn emit_verified_hosted_blob_from_ir(ir: &crate::ir::IrModule, target: crate::codegen::Target) -> Result<VerifiedJitBlob, String> {
    crate::ir::verify::verify_ir_module(ir)?;
    emit_hosted_blob(ir, target).map(|bytes| VerifiedJitBlob { bytes, from_auth_cache: false })
}

pub(crate) fn verified_blob_from_cached_bytes(bytes: Vec<u8>) -> Result<VerifiedJitBlob, String> {
    let guard_size = JIT_GUARD_PAGE.max(pages::host_page_size());
    ffi::validate_blob_header(&bytes, guard_size)?;
    Ok(VerifiedJitBlob { bytes, from_auth_cache: true })
}

pub fn execute_verified_hosted_module(blob: &VerifiedJitBlob) -> Result<i32, String> {
    let _guard = HostExecGuard::enter();
    let _watchdog = crate::sys_limits::MemoryWatchdog::start_for_host();
    let mapped = MappedJitModule::map_verified_blob(&blob.bytes)?;
    Ok(mapped.execute())
}

pub fn map_verified_module(blob: &VerifiedJitBlob) -> Result<MappedJitModule, String> {
    MappedJitModule::map_verified_blob(&blob.bytes)
}

pub fn verify_and_map_hplug(bytes: &[u8], expected_abi: Option<&[u8; 32]>) -> Result<MappedJitModule, String> {
    if bytes.starts_with(crate::rt::plugin_capsule_v3::HPLUG_MAGIC_V3) {
        let cap = crate::rt::plugin_capsule_v3::decode_v3_with_env_trust(bytes, expected_abi)?;
        let sel = crate::rt::plugin_capsule_v3::select_slice_for_host(&cap)
            .ok_or_else(|| "no compatible slice in v3 capsule".to_string())?;
        if sel.kind == crate::rt::plugin_capsule_v3::ARCH_WASM32 {
            return Err("v3 capsule has no native JIT slice for host".to_string());
        }
        return MappedJitModule::map_verified_blob(&sel.bytes);
    }
    let cap = crate::rt::plugin_capsule::decode_and_verify_hplug(bytes, expected_abi)?;
    MappedJitModule::map_verified_blob(&cap.blob)
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn host_exec_guard_recovers_from_panic_and_allows_nested_reentry() {
        let before = active_host_execs();
        let res = std::panic::catch_unwind(|| {
            let _outer = HostExecGuard::enter();
            assert_eq!(HOST_EXEC_DEPTH.with(|d| d.get()), 1);
            let _inner = HostExecGuard::enter();
            assert_eq!(HOST_EXEC_DEPTH.with(|d| d.get()), 2);
            panic!("simulated panic during hosted JIT execution");
        });
        assert!(res.is_err());
        assert_eq!(HOST_EXEC_DEPTH.with(|d| d.get()), 0);
        assert_eq!(active_host_execs(), before);
    }
}
