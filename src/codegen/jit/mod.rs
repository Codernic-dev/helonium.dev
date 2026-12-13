// SPDX-License-Identifier: Apache-2.0

pub mod ffi;
pub mod stitching;

pub use ffi::{execute_hosted_module, MappedJitModule, JIT_GUARD_PAGE};
pub use stitching::{
    emit_hosted_blob, stitch_into_host_template, SURGICAL_MAGIC, SURGICAL_SLOT_CAPACITY,
};
