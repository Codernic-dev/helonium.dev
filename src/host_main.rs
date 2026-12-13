// SPDX-License-Identifier: Apache-2.0

use std::cell::UnsafeCell;
use std::process::ExitCode;

use helonium::codegen::jit::ffi::execute_hosted_module;
use helonium::codegen::jit::{SURGICAL_MAGIC, SURGICAL_SLOT_CAPACITY};

#[repr(C, align(16))]
pub struct SurgicalSlot(pub UnsafeCell<[u8; SURGICAL_SLOT_CAPACITY]>);

/// # Safety
/// Slot contents are file-backed and immutable during execution.
unsafe impl Sync for SurgicalSlot {}

const fn init_surgical_slot() -> [u8; SURGICAL_SLOT_CAPACITY] {
    let mut buf = [0u8; SURGICAL_SLOT_CAPACITY];
    let mut i = 0;
    while i < 16 {
        buf[i] = SURGICAL_MAGIC[i];
        i += 1;
    }
    // Non-zero final byte forces the entire 12 MiB slot into file-backed `__DATA,__data` (never `__bss`).
    buf[SURGICAL_SLOT_CAPACITY - 1] = 0xfe;
    buf
}

#[used]
#[no_mangle]
pub static HELO_SURGICAL_SLOT: SurgicalSlot = SurgicalSlot(UnsafeCell::new(init_surgical_slot()));

fn main() -> ExitCode {
    helonium::rt::set_program_args(std::env::args().collect());

    unsafe {
        let base = HELO_SURGICAL_SLOT.0.get() as *const u8;
        let mut len_bytes = [0u8; 8];
        let mut i = 0;
        while i < 8 {
            len_bytes[i] = std::ptr::read_volatile(base.add(16 + i));
            i += 1;
        }
        let blob_len = u64::from_le_bytes(len_bytes) as usize;
        if blob_len == 0 || 24 + blob_len >= SURGICAL_SLOT_CAPACITY {
            eprintln!(
                "helo-host: empty runtime template binary (use `helo build <file.hl>` to stitch a compiled module)"
            );
            return ExitCode::from(1);
        }

        let blob = std::slice::from_raw_parts(base.add(24), blob_len);
        match execute_hosted_module(blob) {
            Ok(code) => ExitCode::from(code as u8),
            Err(e) => {
                eprintln!("helo runtime error: {}", e);
                ExitCode::from(1)
            }
        }
    }
}
