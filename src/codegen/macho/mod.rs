// SPDX-License-Identifier: Apache-2.0

pub mod codesign;
pub mod emitter;
pub mod fat;
pub mod headers;
pub mod sha256;
pub mod writer;

pub use codesign::resign_macho_modified_range;
pub use emitter::{emit_macho64, emit_macho64_with_entry};
pub use fat::emit_macho_universal;
pub use headers::{CpuArch, CODE_OFFSET, TEXT_VMADDR};
