// SPDX-License-Identifier: Apache-2.0

pub mod ffi;
pub mod stitching;

use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{OnceLock, RwLock, RwLockWriteGuard};

pub use ffi::{MappedJitModule, JIT_GUARD_PAGE};
pub use stitching::{
    emit_hosted_blob, stitch_into_host_template, SURGICAL_MAGIC, SURGICAL_SLOT_CAPACITY,
};

static HOST_ARENA_RWLOCK: OnceLock<RwLock<()>> = OnceLock::new();
static HOST_ACTIVE_EXECS: AtomicUsize = AtomicUsize::new(0);

fn arena_rwlock() -> &'static RwLock<()> {
    HOST_ARENA_RWLOCK.get_or_init(|| RwLock::new(()))
}

/// Acquires an exclusive write lock over host ephemeral runtime arenas.
pub fn lock_host_exec() -> RwLockWriteGuard<'static, ()> {
    arena_rwlock().write().unwrap_or_else(|e| e.into_inner())
}

fn try_reclaim_ephemeral_arenas() {
    if crate::rt::plugin_sandbox::current_epoch() != 0 {
        return;
    }
    if let Ok(_w) = arena_rwlock().try_write() {
        if HOST_ACTIVE_EXECS.load(Ordering::Acquire) == 0 {
            crate::rt::store::reset_str_and_vec_arenas();
            crate::rt::bytes_store::reset_all_bytes_shards();
            crate::rt::containers::reset_all_slabs();
        }
    }
}

/// Executes a hosted JIT blob concurrently while reclaiming arenas only when idle.
pub fn execute_hosted_module(blob: &[u8]) -> Result<i32, String> {
    let res = {
        let _read = arena_rwlock().read().unwrap_or_else(|e| e.into_inner());
        HOST_ACTIVE_EXECS.fetch_add(1, Ordering::AcqRel);
        let r = ffi::execute_hosted_module(blob);
        HOST_ACTIVE_EXECS.fetch_sub(1, Ordering::AcqRel);
        r
    };
    if HOST_ACTIVE_EXECS.load(Ordering::Acquire) == 0 {
        try_reclaim_ephemeral_arenas();
    }
    res
}
