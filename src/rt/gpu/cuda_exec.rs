// SPDX-License-Identifier: Apache-2.0

use std::ffi::CString;
use std::sync::OnceLock;
use crate::codegen::cuda::ptx_ternary::emit_ptx_ternary_kernel;
use super::dynlib::DynLib;
use super::weight_cache::{lookup_or_insert, CachedBuffer};

pub struct CudaCtx {
    lib: DynLib,
    ctx: usize,
    _module: usize,
    func: usize,
}

fn init_cuda_ctx() -> Option<CudaCtx> {
    let lib = DynLib::open_any(&["libcuda.so.1", "libcuda.so"])?;
    if lib.call("cuInit", &[0]).ok()? != 0 { return None; }
    let mut ctx = [0usize; 1];
    if lib.call("cuCtxCreate_v2", &[ctx.as_mut_ptr() as u64, 0, 0]).ok()? != 0 { return None; }
    let mut ptx = String::from(".version 8.0\n.target sm_70\n.address_size 64\n\n");
    ptx.push_str(&emit_ptx_ternary_kernel("helo_bitnet_gemv"));
    let c_ptx = CString::new(ptx).ok()?;
    let (mut module, mut func) = ([0usize; 1], [0usize; 1]);
    if lib.call("cuModuleLoadData", &[module.as_mut_ptr() as u64, c_ptx.as_ptr() as u64]).ok()? != 0
        || lib.call("cuModuleGetFunction", &[func.as_mut_ptr() as u64, module[0] as u64, c"helo_bitnet_gemv".as_ptr() as u64]).ok()? != 0
    {
        let _ = lib.call("cuCtxDestroy_v2", &[ctx[0] as u64]);
        return None;
    }
    Some(CudaCtx { lib, ctx: ctx[0], _module: module[0], func: func[0] })
}

fn ctx() -> Option<&'static CudaCtx> {
    static CTX: OnceLock<Option<CudaCtx>> = OnceLock::new();
    CTX.get_or_init(init_cuda_ctx).as_ref()
}

pub fn cuda_kernel_loaded() -> bool {
    ctx().is_some_and(|c| c.func != 0)
}

pub fn ensure_cuda_weights_cached(w: &[u8]) -> Result<CachedBuffer, String> {
    let c = ctx().ok_or_else(|| "CUDA driver unavailable".to_string())?;
    lookup_or_insert(
        1,
        w,
        || {
            let mut dptr = [0u64; 1];
            if c.lib.call("cuMemAlloc_v2", &[dptr.as_mut_ptr() as u64, w.len().max(4) as u64])? != 0 {
                return Err("cuMemAlloc_v2 failed".into());
            }
            if c.lib.call("cuMemcpyHtoD_v2", &[dptr[0], w.as_ptr() as u64, w.len() as u64])? != 0 {
                let _ = c.lib.call("cuMemFree_v2", &[dptr[0]]);
                return Err("cuMemcpyHtoD_v2 failed".into());
            }
            Ok(CachedBuffer { backend_tag: 1, dev_handle: dptr[0], mem_handle: 0, byte_len: w.len() })
        },
        |old| { let _ = c.lib.call("cuMemFree_v2", &[old.dev_handle]); },
    )
}

impl Drop for CudaCtx {
    fn drop(&mut self) {
        if self.ctx != 0 { let _ = self.lib.call("cuCtxDestroy_v2", &[self.ctx as u64]); }
    }
}
