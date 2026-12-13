// SPDX-License-Identifier: Apache-2.0

use std::sync::OnceLock;
use super::dynlib::DynLib;
use super::weight_cache::{lookup_or_insert, CachedBuffer};
use crate::codegen::spirv::emit_standalone_ternary_spirv;

#[repr(C)] struct VkApp { s: u32, p: usize, a: usize, av: u32, e: usize, ev: u32, v: u32 }
#[repr(C)] struct VkInstInfo { s: u32, p: usize, f: u32, app: usize, lc: u32, ln: usize, ec: u32, en: usize }
#[repr(C)] struct VkQueueReq { s: u32, p: usize, f: u32, qf: u32, qc: u32, pr: usize }
#[repr(C)] struct VkDevInfo { s: u32, p: usize, f: u32, qc: u32, qi: usize, lc: u32, ln: usize, ec: u32, en: usize, feat: usize }
#[repr(C)] struct VkShaderInfo { s: u32, p: usize, f: u32, size: usize, code: usize }
#[repr(C)] struct VkBufInfo { s: u32, p: usize, f: u32, size: u64, usage: u32, mode: u32, qfc: u32, qf: usize }
#[repr(C)] struct VkMemAlloc { s: u32, p: usize, size: u64, mem_idx: u32 }
#[repr(C)] #[derive(Copy, Clone)] struct VkQFamily { flags: u32, cnt: u32, ts: u32, gx: u32, gy: u32, gz: u32 }
#[repr(C)] #[derive(Copy, Clone)] struct VkMemType { flags: u32, heap: u32 }
#[repr(C)] struct VkMemProps { cnt: u32, types: [VkMemType; 32], hcnt: u32, heaps: [[u64; 2]; 16] }

pub struct VulkanCtx {
    lib: DynLib,
    inst: usize,
    device: usize,
    mem_type: u32,
    shader_mod: u64,
    _queue_family: u32,
}

fn open_vk() -> Option<DynLib> {
    #[cfg(target_os = "macos")]
    let candidates = ["libMoltenVK.dylib", "libvulkan.1.dylib"];
    #[cfg(not(target_os = "macos"))]
    let candidates = ["libvulkan.so.1", "libvulkan.so"];
    DynLib::open_any(&candidates)
}

fn find_compute_queue(lib: &DynLib, phys: usize) -> Option<u32> {
    let mut cnt = [0u32; 1];
    lib.call("vkGetPhysicalDeviceQueueFamilyProperties", &[phys as u64, cnt.as_mut_ptr() as u64, 0]).ok()?;
    let n = (cnt[0] as usize).min(16);
    if n == 0 { return None; }
    let mut props = vec![VkQFamily { flags: 0, cnt: 0, ts: 0, gx: 0, gy: 0, gz: 0 }; n];
    let mut got = [n as u32; 1];
    lib.call("vkGetPhysicalDeviceQueueFamilyProperties", &[phys as u64, got.as_mut_ptr() as u64, props.as_mut_ptr() as u64]).ok()?;
    props.iter().position(|q| (q.flags & 0x02) != 0 || (q.flags & 0x01) != 0).map(|i| i as u32)
}

fn find_host_mem_type(lib: &DynLib, phys: usize) -> Option<u32> {
    let mut mp = [VkMemProps { cnt: 0, types: [VkMemType { flags: 0, heap: 0 }; 32], hcnt: 0, heaps: [[0; 2]; 16] }];
    lib.call("vkGetPhysicalDeviceMemoryProperties", &[phys as u64, mp.as_mut_ptr() as u64]).ok()?;
    let n = (mp[0].cnt as usize).min(32);
    mp[0].types[..n].iter().position(|t| (t.flags & 0x06) == 0x06)
        .or_else(|| mp[0].types[..n].iter().position(|t| (t.flags & 0x01) != 0))
        .map(|i| i as u32)
}

fn init_vulkan_ctx() -> Option<VulkanCtx> {
    let lib = open_vk()?;
    let app = [VkApp { s: 0, p: 0, a: 0, av: 1, e: 0, ev: 1, v: 1 << 22 }];
    let ci = [VkInstInfo { s: 1, p: 0, f: 0, app: app.as_ptr() as usize, lc: 0, ln: 0, ec: 0, en: 0 }];
    let mut inst = [0usize; 1];
    if lib.call("vkCreateInstance", &[ci.as_ptr() as u64, 0, inst.as_mut_ptr() as u64]).ok()? != 0 { return None; }
    let mut dc = [0u32; 1];
    if lib.call("vkEnumeratePhysicalDevices", &[inst[0] as u64, dc.as_mut_ptr() as u64, 0]).ok()? != 0 || dc[0] == 0 {
        let _ = lib.call("vkDestroyInstance", &[inst[0] as u64, 0]);
        return None;
    }
    let mut devs = [0usize; 1];
    let mut got = [1u32; 1];
    let _ = lib.call("vkEnumeratePhysicalDevices", &[inst[0] as u64, got.as_mut_ptr() as u64, devs.as_mut_ptr() as u64]);
    let phys = devs[0];
    let (Some(qf), Some(mem_type)) = (find_compute_queue(&lib, phys), find_host_mem_type(&lib, phys)) else {
        let _ = lib.call("vkDestroyInstance", &[inst[0] as u64, 0]);
        return None;
    };
    let prio = [1.0f32; 1];
    let qreq = [VkQueueReq { s: 2, p: 0, f: 0, qf, qc: 1, pr: prio.as_ptr() as usize }];
    let di = [VkDevInfo { s: 3, p: 0, f: 0, qc: 1, qi: qreq.as_ptr() as usize, lc: 0, ln: 0, ec: 0, en: 0, feat: 0 }];
    let mut dev = [0usize; 1];
    if lib.call("vkCreateDevice", &[phys as u64, di.as_ptr() as u64, 0, dev.as_mut_ptr() as u64]).ok()? != 0 {
        let _ = lib.call("vkDestroyInstance", &[inst[0] as u64, 0]);
        return None;
    }
    let spv = emit_standalone_ternary_spirv();
    let si = [VkShaderInfo { s: 16, p: 0, f: 0, size: spv.len(), code: spv.as_ptr() as usize }];
    let mut smod = [0u64; 1];
    if lib.call("vkCreateShaderModule", &[dev[0] as u64, si.as_ptr() as u64, 0, smod.as_mut_ptr() as u64]).ok()? != 0 {
        let _ = lib.call("vkDestroyDevice", &[dev[0] as u64, 0]);
        let _ = lib.call("vkDestroyInstance", &[inst[0] as u64, 0]);
        return None;
    }
    Some(VulkanCtx { lib, inst: inst[0], device: dev[0], mem_type, shader_mod: smod[0], _queue_family: qf })
}

fn ctx() -> Option<&'static VulkanCtx> {
    static CTX: OnceLock<Option<VulkanCtx>> = OnceLock::new();
    CTX.get_or_init(init_vulkan_ctx).as_ref()
}

pub fn vulkan_shader_validated() -> bool {
    ctx().is_some_and(|c| c.shader_mod != 0)
}

pub fn ensure_vulkan_weights_cached(w: &[u8]) -> Result<CachedBuffer, String> {
    let c = ctx().ok_or_else(|| "vulkan compute device unavailable".to_string())?;
    let padded_len = ((w.len().max(4) + 3) & !3) as u64;
    lookup_or_insert(2, w, || alloc_vk_ssbo(c, padded_len), |old| free_vk_ssbo(c, old))
}

fn alloc_vk_ssbo(c: &VulkanCtx, byte_len: u64) -> Result<CachedBuffer, String> {
    let bi = [VkBufInfo { s: 12, p: 0, f: 0, size: byte_len, usage: 0x20, mode: 0, qfc: 0, qf: 0 }];
    let mut buf = [0u64; 1];
    if c.lib.call("vkCreateBuffer", &[c.device as u64, bi.as_ptr() as u64, 0, buf.as_mut_ptr() as u64])? != 0 {
        return Err("vkCreateBuffer failed".into());
    }
    let mut reqs = [0u64; 3];
    let _ = c.lib.call("vkGetBufferMemoryRequirements", &[c.device as u64, buf[0], reqs.as_mut_ptr() as u64]);
    let ma = [VkMemAlloc { s: 5, p: 0, size: reqs[0].max(byte_len), mem_idx: c.mem_type }];
    let mut mem = [0u64; 1];
    if c.lib.call("vkAllocateMemory", &[c.device as u64, ma.as_ptr() as u64, 0, mem.as_mut_ptr() as u64])? != 0 {
        let _ = c.lib.call("vkDestroyBuffer", &[c.device as u64, buf[0], 0]);
        return Err("vkAllocateMemory failed".into());
    }
    let _ = c.lib.call("vkBindBufferMemory", &[c.device as u64, buf[0], mem[0], 0]);
    Ok(CachedBuffer { backend_tag: 2, dev_handle: buf[0], mem_handle: mem[0], byte_len: byte_len as usize })
}

fn free_vk_ssbo(c: &VulkanCtx, old: CachedBuffer) {
    let _ = c.lib.call("vkDestroyBuffer", &[c.device as u64, old.dev_handle, 0]);
    let _ = c.lib.call("vkFreeMemory", &[c.device as u64, old.mem_handle, 0]);
}

impl Drop for VulkanCtx {
    fn drop(&mut self) {
        if self.shader_mod != 0 { let _ = self.lib.call("vkDestroyShaderModule", &[self.device as u64, self.shader_mod, 0]); }
        if self.device != 0 { let _ = self.lib.call("vkDestroyDevice", &[self.device as u64, 0]); }
        if self.inst != 0 { let _ = self.lib.call("vkDestroyInstance", &[self.inst as u64, 0]); }
    }
}
