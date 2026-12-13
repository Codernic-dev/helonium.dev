// SPDX-License-Identifier: Apache-2.0

use std::ffi::CStr;
use super::dynlib::DynLib;

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct CudaProbe {
    pub device_count: i64,
    pub device_name: String,
}

fn open_cuda_lib() -> Option<DynLib> {
    DynLib::open_any(&["libcuda.so.1", "libcuda.so"])
}

pub fn probe_cuda() -> Option<CudaProbe> {
    let lib = open_cuda_lib()?;
    if lib.call("cuInit", &[0]).ok()? != 0 {
        return None;
    }
    let mut count = [0i32; 1];
    if lib.call("cuDeviceGetCount", &[count.as_mut_ptr() as u64]).ok()? != 0 || count[0] <= 0 {
        return None;
    }
    let mut dev = [0i32; 1];
    let mut name_buf = [0u8; 128];
    let mut name = "NVIDIA CUDA GPU".to_string();
    if lib.call("cuDeviceGet", &[dev.as_mut_ptr() as u64, 0]).is_ok_and(|r| r == 0)
        && lib
            .call("cuDeviceGetName", &[name_buf.as_mut_ptr() as u64, 127, dev[0] as u64])
            .is_ok_and(|r| r == 0)
    {
        if let Ok(s) = CStr::from_bytes_until_nul(&name_buf) {
            let txt = s.to_string_lossy().trim().to_string();
            if !txt.is_empty() {
                name = txt;
            }
        }
    }
    Some(CudaProbe { device_count: count[0] as i64, device_name: name })
}

pub fn verify_ptx_jit_load(ptx_cstr: &CStr, kernel_name: &CStr) -> Result<(), String> {
    let lib = open_cuda_lib().ok_or_else(|| "CUDA driver unavailable".to_string())?;
    if lib.call("cuInit", &[0])? != 0 {
        return Err("cuInit failed".to_string());
    }
    let mut ctx = [0usize; 1];
    if lib.call("cuCtxCreate_v2", &[ctx.as_mut_ptr() as u64, 0, 0])? != 0 {
        return Err("cuCtxCreate_v2 failed".to_string());
    }
    let mut module = [0usize; 1];
    let mut func = [0usize; 1];
    let load_res = lib.call("cuModuleLoadData", &[module.as_mut_ptr() as u64, ptx_cstr.as_ptr() as u64]);
    let fn_res = if load_res.is_ok_and(|r| r == 0) {
        lib.call(
            "cuModuleGetFunction",
            &[func.as_mut_ptr() as u64, module[0] as u64, kernel_name.as_ptr() as u64],
        )
    } else {
        Err("cuModuleLoadData failed".to_string())
    };
    let _ = lib.call("cuCtxDestroy_v2", &[ctx[0] as u64]);
    if fn_res.is_ok_and(|r| r == 0) {
        Ok(())
    } else {
        Err("CUDA PTX JIT load verification failed".to_string())
    }
}
