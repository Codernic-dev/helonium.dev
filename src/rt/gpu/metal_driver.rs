// SPDX-License-Identifier: Apache-2.0

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct MetalProbe {
    pub device_count: i64,
    pub device_name: String,
}

#[cfg(target_os = "macos")]
pub fn probe_metal() -> Option<MetalProbe> {
    use super::dynlib::DynLib;
    let lib = DynLib::open_any(&["/System/Library/Frameworks/Metal.framework/Metal"])?;
    let dev = lib.call("MTLCreateSystemDefaultDevice", &[]).ok()?;
    if dev == 0 {
        return None;
    }
    Some(MetalProbe { device_count: 1, device_name: "Apple Metal System Device".to_string() })
}

#[cfg(not(target_os = "macos"))]
pub fn probe_metal() -> Option<MetalProbe> {
    None
}
