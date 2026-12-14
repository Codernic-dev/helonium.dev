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
pub(super) struct LandlockRulesetAttr {
    pub(super) handled_access_fs: u64,
}

pub(super) const SYS_LANDLOCK_CREATE_RULESET: std::ffi::c_long = 444;
pub(super) const SYS_LANDLOCK_RESTRICT_SELF: std::ffi::c_long = 446;
pub(super) const LANDLOCK_ACCESS_FS_ALL_V1: u64 = 0x1fff;

pub(super) fn is_landlock_unsupported(errno: Option<i32>) -> bool {
    const ENOSYS: i32 = 38;
    const EOPNOTSUPP: i32 = 95;
    matches!(errno, Some(ENOSYS | EOPNOTSUPP))
}

#[cfg(target_arch = "x86_64")]
const ARCH_CFG: (u32, u32, bool, &[u32]) = (
    0xc000_003e,
    9,
    true,
    &[0, 1, 5, 11, 12, 15, 20, 28, 60, 131, 202, 228, 231, 318],
);

#[cfg(target_arch = "aarch64")]
const ARCH_CFG: (u32, u32, bool, &[u32]) = (
    0xc000_00b7,
    222,
    false,
    &[63, 64, 66, 80, 93, 94, 98, 113, 132, 139, 214, 215, 233, 278],
);

#[cfg(not(any(target_arch = "x86_64", target_arch = "aarch64")))]
const ARCH_CFG: (u32, u32, bool, &[u32]) = (0, u32::MAX, false, &[]);

pub(super) fn build_seccomp_bpf() -> Vec<SockFilter> {
    const KILL: u32 = 0x8000_0000;
    const ALLOW: u32 = 0x7fff_0000;
    let (arch, mmap_nr, block_x32, allow) = ARCH_CFG;
    let mut bpf = Vec::with_capacity(allow.len() * 2 + 20);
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
        bpf.extend_from_slice(&[
            SockFilter { code: 0x15, jt: 0, jf: 8, k: mmap_nr },
            SockFilter { code: 0x20, jt: 0, jf: 0, k: 32 },
            SockFilter { code: 0x54, jt: 0, jf: 0, k: 0x4 },
            SockFilter { code: 0x15, jt: 0, jf: 4, k: 0 },
            SockFilter { code: 0x20, jt: 0, jf: 0, k: 40 },
            SockFilter { code: 0x54, jt: 0, jf: 0, k: 0x23 },
            SockFilter { code: 0x15, jt: 0, jf: 1, k: 0x22 },
            SockFilter { code: 0x06, jt: 0, jf: 0, k: ALLOW },
            SockFilter { code: 0x06, jt: 0, jf: 0, k: KILL },
        ]);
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
    use super::{build_seccomp_bpf, is_landlock_unsupported, ARCH_CFG};

    #[test]
    fn seccomp_allowlist_excludes_wx_and_dangerous_syscalls() {
        let allow = ARCH_CFG.3;
        #[cfg(target_arch = "x86_64")]
        let forbidden = [9u32, 10, 329, 425, 426, 323, 310, 311, 298, 321, 59, 322];
        #[cfg(target_arch = "aarch64")]
        let forbidden = [222u32, 226, 288, 425, 426, 282, 270, 271, 241, 280, 221, 281];
        #[cfg(not(any(target_arch = "x86_64", target_arch = "aarch64")))]
        let forbidden: [u32; 0] = [];
        for nr in forbidden {
            assert!(!allow.contains(&nr), "syscall {nr} must not be unconditionally allowed");
        }
        assert!(build_seccomp_bpf().len() > 20);
        assert!(is_landlock_unsupported(Some(38)));
        assert!(is_landlock_unsupported(Some(95)));
        assert!(!is_landlock_unsupported(Some(1)));
    }
}
