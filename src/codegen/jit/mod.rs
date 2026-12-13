// SPDX-License-Identifier: Apache-2.0

pub mod ffi;
pub mod stitching;

use std::sync::{Mutex, MutexGuard, OnceLock};

pub use ffi::{MappedJitModule, JIT_GUARD_PAGE};
pub use stitching::{
    emit_hosted_blob, stitch_into_host_template, SURGICAL_MAGIC, SURGICAL_SLOT_CAPACITY,
};

static HOST_EXEC_LOCK: OnceLock<Mutex<()>> = OnceLock::new();

/// Acquires the process-wide host JIT lock protecting ephemeral runtime arenas.
pub fn lock_host_exec() -> MutexGuard<'static, ()> {
    HOST_EXEC_LOCK.get_or_init(|| Mutex::new(())).lock().unwrap_or_else(|e| e.into_inner())
}

/// Executes a hosted JIT blob while serializing ephemeral runtime arena resets.
pub fn execute_hosted_module(blob: &[u8]) -> Result<i32, String> {
    let _guard = lock_host_exec();
    ffi::execute_hosted_module(blob)
}
