// SPDX-License-Identifier: Apache-2.0

#[cfg(unix)]
use std::ffi::CString;
use crate::rt::ffi::{call_extern_c_i64, call_extern_c_in_handle};

pub struct DynLib {
    handle: u64,
}

fn dlopen_global_flags() -> u64 {
    #[cfg(target_os = "macos")]
    { 0x1 | 0x8 }
    #[cfg(not(target_os = "macos"))]
    { 0x1 | 0x100 }
}

impl DynLib {
    pub fn open_any(candidates: &[&str]) -> Option<Self> {
        #[cfg(unix)]
        {
            let flags = dlopen_global_flags();
            for &name in candidates {
                let Ok(cstr) = CString::new(name) else { continue; };
                if let Ok(h) = call_extern_c_i64("dlopen", &[cstr.as_ptr() as u64, flags]) {
                    if h != 0 {
                        return Some(Self { handle: h });
                    }
                }
            }
            None
        }
        #[cfg(not(unix))]
        {
            let _ = (candidates, dlopen_global_flags());
            None
        }
    }

    pub fn call(&self, sym: &str, args: &[u64]) -> Result<u64, String> {
        if self.handle == 0 {
            return Err("closed dynamic library handle".to_string());
        }
        call_extern_c_in_handle(self.handle as usize, sym, args)
    }
}

impl Drop for DynLib {
    fn drop(&mut self) {
        if self.handle != 0 {
            let _ = call_extern_c_i64("dlclose", &[self.handle]);
            self.handle = 0;
        }
    }
}
