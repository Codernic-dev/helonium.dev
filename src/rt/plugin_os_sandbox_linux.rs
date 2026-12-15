// SPDX-License-Identifier: Apache-2.0

#[path = "plugin_os_sandbox_linux_seccomp.rs"]
mod seccomp;

pub(super) use seccomp::{build_seccomp_bpf, SockFprog};

#[repr(C)]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) struct LandlockRulesetAttr {
    pub(super) handled_access_fs: u64,
    pub(super) handled_access_net: u64,
    pub(super) scoped: u64,
}

pub(super) const SYS_CLOSE_RANGE: std::ffi::c_long = 436;
pub(super) const SYS_LANDLOCK_CREATE_RULESET: std::ffi::c_long = 444;
pub(super) const SYS_LANDLOCK_RESTRICT_SELF: std::ffi::c_long = 446;
pub(super) const LANDLOCK_CREATE_RULESET_VERSION: usize = 1;
pub(super) const LANDLOCK_ACCESS_FS_ALL_V1: u64 = 0x1fff;
pub(super) const LANDLOCK_ACCESS_FS_REFER: u64 = 1 << 13;
pub(super) const LANDLOCK_ACCESS_FS_TRUNCATE: u64 = 1 << 14;
pub(super) const LANDLOCK_ACCESS_FS_IOCTL_DEV: u64 = 1 << 15;
pub(super) const LANDLOCK_ACCESS_NET_ALL_V4: u64 = 0x3;
pub(super) const LANDLOCK_SCOPE_ALL_V6: u64 = 0x3;

pub(super) fn landlock_ruleset_attr_for_abi(abi: std::ffi::c_long) -> (LandlockRulesetAttr, usize) {
    let mut fs = LANDLOCK_ACCESS_FS_ALL_V1;
    if abi >= 2 { fs |= LANDLOCK_ACCESS_FS_REFER; }
    if abi >= 3 { fs |= LANDLOCK_ACCESS_FS_TRUNCATE; }
    if abi >= 5 { fs |= LANDLOCK_ACCESS_FS_IOCTL_DEV; }
    let net = if abi >= 4 { LANDLOCK_ACCESS_NET_ALL_V4 } else { 0u64 };
    let (scoped, size) = if abi >= 6 { (LANDLOCK_SCOPE_ALL_V6, 24usize) }
        else if abi >= 4 { (0u64, 16usize) } else { (0u64, 8usize) };
    (LandlockRulesetAttr { handled_access_fs: fs, handled_access_net: net, scoped }, size)
}

pub(super) fn is_landlock_unsupported(errno: Option<i32>) -> bool {
    matches!(errno, Some(38 | 95))
}

#[cfg(test)]
mod tests {
    use super::{is_landlock_unsupported, landlock_ruleset_attr_for_abi};

    #[test]
    fn landlock_ruleset_attr_scales_across_abi_v1_to_v6() {
        assert_eq!(landlock_ruleset_attr_for_abi(1).1, 8);
        assert_eq!(landlock_ruleset_attr_for_abi(2).0.handled_access_fs, 0x3fff);
        assert_eq!(landlock_ruleset_attr_for_abi(3).0.handled_access_fs, 0x7fff);
        let (a4, s4) = landlock_ruleset_attr_for_abi(4);
        assert_eq!((a4.handled_access_net, s4), (0x3, 16));
        assert_eq!(landlock_ruleset_attr_for_abi(5).0.handled_access_fs, 0xffff);
        let (a6, s6) = landlock_ruleset_attr_for_abi(6);
        assert_eq!((a6.handled_access_fs, a6.handled_access_net, a6.scoped, s6), (0xffff, 0x3, 0x3, 24));
        assert!(is_landlock_unsupported(Some(38)) && is_landlock_unsupported(Some(95)));
        assert!(!is_landlock_unsupported(Some(1)));
    }
}
