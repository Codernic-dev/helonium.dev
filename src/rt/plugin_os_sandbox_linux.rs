// SPDX-License-Identifier: Apache-2.0

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[repr(C)]
pub(super) struct SockFilter {
    pub(super) code: u16,
    pub(super) jt: u8,
    pub(super) jf: u8,
    pub(super) k: u32,
}

#[repr(C)]
pub(super) struct SockFprog {
    pub(super) len: u16,
    pub(super) filter: usize,
}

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
    const ENOSYS: i32 = 38;
    const EOPNOTSUPP: i32 = 95;
    matches!(errno, Some(ENOSYS | EOPNOTSUPP))
}

type ArchSeccompCfg = (u32, u32, bool, &'static [u32]);

#[cfg(any(target_arch = "x86_64", test))]
const X86_64_CFG: ArchSeccompCfg = (
    0xc000_003e,
    9,
    true,
    &[0, 1, 5, 11, 12, 15, 20, 28, 60, 131, 202, 228, 231, 318],
);

#[cfg(any(target_arch = "aarch64", test))]
const AARCH64_CFG: ArchSeccompCfg = (
    0xc000_00b7,
    222,
    false,
    &[63, 64, 66, 80, 93, 94, 98, 113, 132, 139, 214, 215, 233, 278],
);

#[cfg(target_arch = "x86_64")]
const ARCH_CFG: ArchSeccompCfg = X86_64_CFG;

#[cfg(target_arch = "aarch64")]
const ARCH_CFG: ArchSeccompCfg = AARCH64_CFG;

#[cfg(not(any(target_arch = "x86_64", target_arch = "aarch64")))]
const ARCH_CFG: ArchSeccompCfg = (0, u32::MAX, false, &[]);

pub(super) fn build_seccomp_bpf() -> Vec<SockFilter> {
    let (arch, mmap_nr, block_x32, allow) = ARCH_CFG;
    build_seccomp_bpf_for(arch, mmap_nr, block_x32, allow)
}

fn push_mmap_filter(bpf: &mut Vec<SockFilter>, mmap_nr: u32, allow: u32, kill: u32) {
    // Allow only MAP_PRIVATE | MAP_ANONYMOUS (0x22) with optional MAP_NORESERVE (0x4000).
    const MAP_FLAGS_MASK: u32 = !0x4000u32;
    bpf.extend_from_slice(&[
        SockFilter { code: 0x15, jt: 0, jf: 12, k: mmap_nr },
        SockFilter { code: 0x20, jt: 0, jf: 0, k: 36 },
        SockFilter { code: 0x15, jt: 0, jf: 9, k: 0 },
        SockFilter { code: 0x20, jt: 0, jf: 0, k: 32 },
        SockFilter { code: 0x54, jt: 0, jf: 0, k: !0x3u32 },
        SockFilter { code: 0x15, jt: 0, jf: 6, k: 0 },
        SockFilter { code: 0x20, jt: 0, jf: 0, k: 44 },
        SockFilter { code: 0x15, jt: 0, jf: 4, k: 0 },
        SockFilter { code: 0x20, jt: 0, jf: 0, k: 40 },
        SockFilter { code: 0x54, jt: 0, jf: 0, k: MAP_FLAGS_MASK },
        SockFilter { code: 0x15, jt: 0, jf: 1, k: 0x22 },
        SockFilter { code: 0x06, jt: 0, jf: 0, k: allow },
        SockFilter { code: 0x06, jt: 0, jf: 0, k: kill },
    ]);
}

pub(super) fn build_seccomp_bpf_for(arch: u32, mmap_nr: u32, block_x32: bool, allow: &[u32]) -> Vec<SockFilter> {
    const KILL: u32 = 0x8000_0000;
    const ALLOW: u32 = 0x7fff_0000;
    let mut bpf = Vec::with_capacity(allow.len() * 2 + 24);
    if arch != 0 {
        bpf.extend_from_slice(&[
            SockFilter { code: 0x20, jt: 0, jf: 0, k: 4 },
            SockFilter { code: 0x15, jt: 1, jf: 0, k: arch },
            SockFilter { code: 0x06, jt: 0, jf: 0, k: KILL },
            SockFilter { code: 0x20, jt: 0, jf: 0, k: 0 },
        ]);
        if block_x32 {
            bpf.extend_from_slice(&[
                SockFilter { code: 0x35, jt: 0, jf: 1, k: 0x4000_0000 },
                SockFilter { code: 0x06, jt: 0, jf: 0, k: KILL },
            ]);
        }
        push_mmap_filter(&mut bpf, mmap_nr, ALLOW, KILL);
    }
    bpf.push(SockFilter { code: 0x20, jt: 0, jf: 0, k: 0 });
    for &nr in allow {
        bpf.push(SockFilter { code: 0x15, jt: 0, jf: 1, k: nr });
        bpf.push(SockFilter { code: 0x06, jt: 0, jf: 0, k: ALLOW });
    }
    bpf.push(SockFilter { code: 0x06, jt: 0, jf: 0, k: KILL });
    bpf
}

#[cfg(test)]
mod tests {
    use super::{
        build_seccomp_bpf, build_seccomp_bpf_for, is_landlock_unsupported,
        landlock_ruleset_attr_for_abi, AARCH64_CFG, X86_64_CFG,
    };

    #[test]
    fn landlock_ruleset_attr_scales_across_abi_v1_to_v6() {
        let (a1, s1) = landlock_ruleset_attr_for_abi(1);
        assert_eq!((a1.handled_access_fs, a1.handled_access_net, a1.scoped, s1), (0x1fff, 0, 0, 8));
        let (a2, s2) = landlock_ruleset_attr_for_abi(2);
        assert_eq!((a2.handled_access_fs, a2.handled_access_net, a2.scoped, s2), (0x3fff, 0, 0, 8));
        let (a3, s3) = landlock_ruleset_attr_for_abi(3);
        assert_eq!((a3.handled_access_fs, a3.handled_access_net, a3.scoped, s3), (0x7fff, 0, 0, 8));
        let (a4, s4) = landlock_ruleset_attr_for_abi(4);
        assert_eq!((a4.handled_access_fs, a4.handled_access_net, a4.scoped, s4), (0x7fff, 0x3, 0, 16));
        let (a5, s5) = landlock_ruleset_attr_for_abi(5);
        assert_eq!((a5.handled_access_fs, a5.handled_access_net, a5.scoped, s5), (0xffff, 0x3, 0, 16));
        let (a6, s6) = landlock_ruleset_attr_for_abi(6);
        assert_eq!((a6.handled_access_fs, a6.handled_access_net, a6.scoped, s6), (0xffff, 0x3, 0x3, 24));
    }

    #[test]
    fn seccomp_allowlist_excludes_wx_and_dangerous_syscalls() {
        let x86_forbidden = [
            9u32, 10, 25, 30, 59, 101, 157, 165, 246, 298, 310, 311, 319, 320, 321, 322, 323, 329,
            425, 426, 435, 447,
        ];
        for nr in x86_forbidden {
            assert!(!X86_64_CFG.3.contains(&nr), "x86_64 syscall {nr} must not be allowed");
        }
        let arm_forbidden = [
            40u32, 104, 117, 167, 196, 216, 221, 222, 226, 241, 270, 271, 279, 280, 281, 282, 288,
            294, 425, 426, 435, 447,
        ];
        for nr in arm_forbidden {
            assert!(!AARCH64_CFG.3.contains(&nr), "aarch64 syscall {nr} must not be allowed");
        }
        let x86_bpf = build_seccomp_bpf_for(X86_64_CFG.0, X86_64_CFG.1, X86_64_CFG.2, X86_64_CFG.3);
        let arm_bpf = build_seccomp_bpf_for(AARCH64_CFG.0, AARCH64_CFG.1, AARCH64_CFG.2, AARCH64_CFG.3);
        assert!(x86_bpf.iter().any(|f| f.k == 0xc000_003e));
        assert!(x86_bpf.iter().any(|f| f.k == 0x4000_0000));
        assert!(arm_bpf.iter().any(|f| f.k == 0xc000_00b7));
        assert!(arm_bpf.iter().any(|f| f.k == !0x4000u32));
        assert!(x86_bpf.iter().any(|f| f.k == !0x3u32));
        assert!(x86_bpf.iter().any(|f| f.code == 0x20 && f.k == 36));
        assert!(x86_bpf.iter().any(|f| f.code == 0x20 && f.k == 44));
        assert!(arm_bpf.iter().any(|f| f.code == 0x20 && f.k == 36));
        assert!(arm_bpf.iter().any(|f| f.code == 0x20 && f.k == 44));
        assert!(!build_seccomp_bpf().is_empty());
        assert!(is_landlock_unsupported(Some(38)));
        assert!(is_landlock_unsupported(Some(95)));
        assert!(!is_landlock_unsupported(Some(1)));
    }
}
