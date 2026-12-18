// SPDX-License-Identifier: Apache-2.0

use std::process::ExitCode;

use helonium::codegen::jit::ffi::execute_hosted_module;

#[cfg(target_os = "macos")]
use std::cell::UnsafeCell;
#[cfg(target_os = "macos")]
use helonium::codegen::jit::{SURGICAL_MAGIC, SURGICAL_SLOT_CAPACITY};

#[cfg(target_os = "macos")]
#[repr(C, align(16))]
pub struct SurgicalSlot(pub UnsafeCell<[u8; SURGICAL_SLOT_CAPACITY]>);

#[cfg(target_os = "macos")]
unsafe impl Sync for SurgicalSlot {}

#[cfg(target_os = "macos")]
const fn init_surgical_slot() -> [u8; SURGICAL_SLOT_CAPACITY] {
    let mut buf = [0u8; SURGICAL_SLOT_CAPACITY];
    let mut i = 0;
    while i < 16 {
        buf[i] = SURGICAL_MAGIC[i];
        i += 1;
    }
    buf[SURGICAL_SLOT_CAPACITY - 1] = 0xfe;
    buf
}

#[cfg(target_os = "macos")]
#[used]
#[no_mangle]
pub static HELO_SURGICAL_SLOT: SurgicalSlot = SurgicalSlot(UnsafeCell::new(init_surgical_slot()));

#[cfg(not(target_os = "macos"))]
fn read_overlay_blob() -> Option<Vec<u8>> {
    use std::fs::File;
    use std::io::{Read, Seek, SeekFrom};
    use helonium::codegen::jit::OVERLAY_MAGIC;

    let exe = std::env::current_exe().ok()?;
    let mut f = File::open(exe).ok()?;
    let total = f.metadata().ok()?.len();
    if total < 24 { return None; }
    f.seek(SeekFrom::End(-24)).ok()?;
    let mut trailer = [0u8; 24];
    f.read_exact(&mut trailer).ok()?;
    if trailer[8..24] != OVERLAY_MAGIC { return None; }
    let blob_len = u64::from_le_bytes(trailer[0..8].try_into().ok()?);
    if blob_len == 0 || blob_len > total - 24 { return None; }
    let mut blob = vec![0u8; blob_len as usize];
    f.seek(SeekFrom::Start(total - 24 - blob_len)).ok()?;
    f.read_exact(&mut blob).ok()?;
    Some(blob)
}

fn main() -> ExitCode {
    helonium::rt::set_program_args(std::env::args().collect());
    #[cfg(not(target_os = "macos"))]
    let overlay_buf: Vec<u8>;

    unsafe {
        let blob: &[u8];
        #[cfg(target_os = "macos")]
        {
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
            blob = std::slice::from_raw_parts(base.add(24), blob_len);
        }
        #[cfg(not(target_os = "macos"))]
        {
            let Some(loaded) = read_overlay_blob() else {
                eprintln!(
                    "helo-host: empty runtime template binary (use `helo build <file.hl>` to stitch a compiled module)"
                );
                return ExitCode::from(1);
            };
            overlay_buf = loaded;
            blob = &overlay_buf;
        }
        match execute_hosted_module(blob) {
            Ok(code) => ExitCode::from(code as u8),
            Err(e) => {
                eprintln!("helo runtime error: {}", e);
                ExitCode::from(1)
            }
        }
    }
}
