// SPDX-License-Identifier: Apache-2.0

use std::ffi::CStr;
use super::dynlib::DynLib;

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct VulkanProbe {
    pub device_count: i64,
    pub device_name: String,
}

#[repr(C)]
struct VkApplicationInfo {
    s_type: u32,
    p_next: usize,
    p_app_name: usize,
    app_ver: u32,
    p_engine_name: usize,
    engine_ver: u32,
    api_version: u32,
}

#[repr(C)]
struct VkInstanceCreateInfo {
    s_type: u32,
    p_next: usize,
    flags: u32,
    p_app_info: usize,
    enabled_layer_count: u32,
    pp_enabled_layer_names: usize,
    enabled_ext_count: u32,
    pp_enabled_ext_names: usize,
}

#[repr(C)]
struct VkPhysicalDeviceProperties {
    api_version: u32,
    driver_version: u32,
    vendor_id: u32,
    device_id: u32,
    device_type: u32,
    device_name: [u8; 256],
    pipeline_cache_uuid: [u8; 16],
    pad: [u8; 640],
}

fn open_vulkan_lib() -> Option<DynLib> {
    #[cfg(target_os = "macos")]
    let candidates = ["libMoltenVK.dylib", "libvulkan.1.dylib"];
    #[cfg(not(target_os = "macos"))]
    let candidates = ["libvulkan.so.1", "libvulkan.so"];
    DynLib::open_any(&candidates)
}

pub fn probe_vulkan() -> Option<VulkanProbe> {
    let lib = open_vulkan_lib()?;
    let app = [VkApplicationInfo {
        s_type: 0, p_next: 0, p_app_name: 0, app_ver: 1, p_engine_name: 0, engine_ver: 1, api_version: 1 << 22,
    }];
    let info = [VkInstanceCreateInfo {
        s_type: 1, p_next: 0, flags: 0, p_app_info: app.as_ptr() as usize,
        enabled_layer_count: 0, pp_enabled_layer_names: 0, enabled_ext_count: 0, pp_enabled_ext_names: 0,
    }];
    let mut inst = [0usize; 1];
    let rc = lib.call("vkCreateInstance", &[info.as_ptr() as u64, 0, inst.as_mut_ptr() as u64]).ok()?;
    if rc != 0 || inst[0] == 0 {
        return None;
    }
    let out = inspect_vulkan_devices(&lib, inst[0]);
    let _ = lib.call("vkDestroyInstance", &[inst[0] as u64, 0]);
    out
}

fn inspect_vulkan_devices(lib: &DynLib, inst: usize) -> Option<VulkanProbe> {
    let mut count = [0u32; 1];
    if lib.call("vkEnumeratePhysicalDevices", &[inst as u64, count.as_mut_ptr() as u64, 0]).ok()? != 0
        || count[0] == 0
    {
        return None;
    }
    let mut devs = vec![0usize; count[0].min(16) as usize];
    let mut got = [devs.len() as u32; 1];
    let _ = lib.call("vkEnumeratePhysicalDevices", &[inst as u64, got.as_mut_ptr() as u64, devs.as_mut_ptr() as u64]);
    let mut name = "Vulkan Compute GPU".to_string();
    if let Some(first) = devs.first().copied().filter(|&d| d != 0) {
        let mut props = [VkPhysicalDeviceProperties {
            api_version: 0, driver_version: 0, vendor_id: 0, device_id: 0,
            device_type: 0, device_name: [0; 256], pipeline_cache_uuid: [0; 16], pad: [0; 640],
        }];
        if lib.call("vkGetPhysicalDeviceProperties", &[first as u64, props.as_mut_ptr() as u64]).is_ok() {
            if let Ok(s) = CStr::from_bytes_until_nul(&props[0].device_name) {
                let txt = s.to_string_lossy().trim().to_string();
                if !txt.is_empty() {
                    name = txt;
                }
            }
        }
    }
    Some(VulkanProbe { device_count: count[0] as i64, device_name: name })
}
