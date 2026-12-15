// SPDX-License-Identifier: Apache-2.0

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[repr(C)]
pub(crate) struct SockFilter {
    pub(crate) code: u16,
    pub(crate) jt: u8,
    pub(crate) jf: u8,
    pub(crate) k: u32,
}

#[repr(C)]
pub(crate) struct SockFprog {
    pub(crate) len: u16,
    pub(crate) filter: usize,
}

#[derive(Clone, Copy)]
pub(super) struct ArchSeccompCfg {
    pub(super) arch: u32,
    pub(super) mmap_nr: u32,
    pub(super) madvise_nr: u32,
    pub(super) futex_nr: u32,
    pub(super) fd_nrs: &'static [u32],
    pub(super) block_x32: bool,
    pub(super) allow: &'static [u32],
}

#[cfg(any(target_arch = "x86_64", test))]
const X86_64_CFG: ArchSeccompCfg = ArchSeccompCfg {
    arch: 0xc000_003e,
    mmap_nr: 9,
    madvise_nr: 28,
    futex_nr: 202,
    fd_nrs: &[0, 1, 5, 20],
    block_x32: true,
    allow: &[11, 12, 15, 60, 131, 228, 231, 318],
};

#[cfg(any(target_arch = "aarch64", test))]
const AARCH64_CFG: ArchSeccompCfg = ArchSeccompCfg {
    arch: 0xc000_00b7,
    mmap_nr: 222,
    madvise_nr: 233,
    futex_nr: 98,
    fd_nrs: &[63, 64, 66, 80],
    block_x32: false,
    allow: &[93, 94, 113, 132, 139, 214, 215, 278],
};

#[cfg(target_arch = "x86_64")]
const ARCH_CFG: ArchSeccompCfg = X86_64_CFG;
#[cfg(target_arch = "aarch64")]
const ARCH_CFG: ArchSeccompCfg = AARCH64_CFG;
#[cfg(not(any(target_arch = "x86_64", target_arch = "aarch64")))]
const ARCH_CFG: ArchSeccompCfg = ArchSeccompCfg {
    arch: 0, mmap_nr: u32::MAX, madvise_nr: u32::MAX, futex_nr: u32::MAX, fd_nrs: &[], block_x32: false, allow: &[],
};

pub(crate) fn build_seccomp_bpf() -> Vec<SockFilter> { build_seccomp_bpf_for(ARCH_CFG) }

fn push_mmap_filter(bpf: &mut Vec<SockFilter>, mmap_nr: u32, allow: u32, kill: u32) {
    // Allow only MAP_PRIVATE | MAP_ANONYMOUS (0x22) with optional MAP_NORESERVE (0x4000) and offset == 0.
    const MAP_FLAGS_MASK: u32 = !0x4000u32;
    bpf.extend_from_slice(&[
        SockFilter { code: 0x15, jt: 0, jf: 16, k: mmap_nr },
        SockFilter { code: 0x20, jt: 0, jf: 0, k: 36 },
        SockFilter { code: 0x15, jt: 0, jf: 13, k: 0 },
        SockFilter { code: 0x20, jt: 0, jf: 0, k: 32 },
        SockFilter { code: 0x54, jt: 0, jf: 0, k: !0x3u32 },
        SockFilter { code: 0x15, jt: 0, jf: 10, k: 0 },
        SockFilter { code: 0x20, jt: 0, jf: 0, k: 44 },
        SockFilter { code: 0x15, jt: 0, jf: 8, k: 0 },
        SockFilter { code: 0x20, jt: 0, jf: 0, k: 40 },
        SockFilter { code: 0x54, jt: 0, jf: 0, k: MAP_FLAGS_MASK },
        SockFilter { code: 0x15, jt: 0, jf: 5, k: 0x22 },
        SockFilter { code: 0x20, jt: 0, jf: 0, k: 60 },
        SockFilter { code: 0x15, jt: 0, jf: 3, k: 0 },
        SockFilter { code: 0x20, jt: 0, jf: 0, k: 56 },
        SockFilter { code: 0x15, jt: 0, jf: 1, k: 0 },
        SockFilter { code: 0x06, jt: 0, jf: 0, k: allow },
        SockFilter { code: 0x06, jt: 0, jf: 0, k: kill },
    ]);
}

fn push_futex_filter(bpf: &mut Vec<SockFilter>, futex_nr: u32, allow: u32, kill: u32) {
    // Allow non-PI futex ops {0,1,3,4,5,9,10} with optional FUTEX_PRIVATE_FLAG|CLOCK_REALTIME.
    bpf.extend_from_slice(&[
        SockFilter { code: 0x15, jt: 0, jf: 11, k: futex_nr },
        SockFilter { code: 0x20, jt: 0, jf: 0, k: 28 },
        SockFilter { code: 0x15, jt: 0, jf: 8, k: 0 },
        SockFilter { code: 0x20, jt: 0, jf: 0, k: 24 },
        SockFilter { code: 0x54, jt: 0, jf: 0, k: !0x180u32 },
        SockFilter { code: 0x35, jt: 5, jf: 0, k: 11 },
        SockFilter { code: 0x15, jt: 4, jf: 0, k: 2 },
        SockFilter { code: 0x15, jt: 3, jf: 0, k: 6 },
        SockFilter { code: 0x15, jt: 2, jf: 0, k: 7 },
        SockFilter { code: 0x15, jt: 1, jf: 0, k: 8 },
        SockFilter { code: 0x06, jt: 0, jf: 0, k: allow },
        SockFilter { code: 0x06, jt: 0, jf: 0, k: kill },
    ]);
}

fn push_madvise_filter(bpf: &mut Vec<SockFilter>, madvise_nr: u32, allow: u32, kill: u32) {
    // Allow only MADV_NORMAL..=MADV_DONTNEED (0..=4) and MADV_FREE (8).
    bpf.extend_from_slice(&[
        SockFilter { code: 0x15, jt: 0, jf: 8, k: madvise_nr },
        SockFilter { code: 0x20, jt: 0, jf: 0, k: 36 },
        SockFilter { code: 0x15, jt: 0, jf: 5, k: 0 },
        SockFilter { code: 0x20, jt: 0, jf: 0, k: 32 },
        SockFilter { code: 0x35, jt: 1, jf: 0, k: 5 },
        SockFilter { code: 0x06, jt: 0, jf: 0, k: allow },
        SockFilter { code: 0x15, jt: 0, jf: 1, k: 8 },
        SockFilter { code: 0x06, jt: 0, jf: 0, k: allow },
        SockFilter { code: 0x06, jt: 0, jf: 0, k: kill },
    ]);
}

fn push_fd_le_2_filter(bpf: &mut Vec<SockFilter>, fd_nr: u32, allow: u32, kill: u32) {
    // Restrict read/write/writev/fstat to fd <= 2 (stdin/stdout/stderr) with zeroed upper 32 bits.
    bpf.extend_from_slice(&[
        SockFilter { code: 0x15, jt: 0, jf: 6, k: fd_nr },
        SockFilter { code: 0x20, jt: 0, jf: 0, k: 20 },
        SockFilter { code: 0x15, jt: 0, jf: 3, k: 0 },
        SockFilter { code: 0x20, jt: 0, jf: 0, k: 16 },
        SockFilter { code: 0x35, jt: 1, jf: 0, k: 3 },
        SockFilter { code: 0x06, jt: 0, jf: 0, k: allow },
        SockFilter { code: 0x06, jt: 0, jf: 0, k: kill },
    ]);
}

pub(super) fn build_seccomp_bpf_for(cfg: ArchSeccompCfg) -> Vec<SockFilter> {
    const KILL: u32 = 0x8000_0000;
    const ALLOW: u32 = 0x7fff_0000;
    let mut bpf = Vec::with_capacity(cfg.allow.len() * 2 + cfg.fd_nrs.len() * 7 + 52);
    if cfg.arch != 0 {
        bpf.extend_from_slice(&[
            SockFilter { code: 0x20, jt: 0, jf: 0, k: 4 },
            SockFilter { code: 0x15, jt: 1, jf: 0, k: cfg.arch },
            SockFilter { code: 0x06, jt: 0, jf: 0, k: KILL },
            SockFilter { code: 0x20, jt: 0, jf: 0, k: 0 },
        ]);
        if cfg.block_x32 {
            bpf.extend_from_slice(&[
                SockFilter { code: 0x35, jt: 0, jf: 1, k: 0x4000_0000 },
                SockFilter { code: 0x06, jt: 0, jf: 0, k: KILL },
            ]);
        }
        push_mmap_filter(&mut bpf, cfg.mmap_nr, ALLOW, KILL);
        push_madvise_filter(&mut bpf, cfg.madvise_nr, ALLOW, KILL);
        push_futex_filter(&mut bpf, cfg.futex_nr, ALLOW, KILL);
        for &nr in cfg.fd_nrs {
            push_fd_le_2_filter(&mut bpf, nr, ALLOW, KILL);
        }
    }
    bpf.push(SockFilter { code: 0x20, jt: 0, jf: 0, k: 0 });
    for &nr in cfg.allow {
        bpf.push(SockFilter { code: 0x15, jt: 0, jf: 1, k: nr });
        bpf.push(SockFilter { code: 0x06, jt: 0, jf: 0, k: ALLOW });
    }
    bpf.push(SockFilter { code: 0x06, jt: 0, jf: 0, k: KILL });
    bpf
}

#[cfg(test)]
mod tests {
    use super::{build_seccomp_bpf, build_seccomp_bpf_for, AARCH64_CFG, X86_64_CFG};

    #[test]
    fn seccomp_allowlist_excludes_wx_and_arg_filters_madvise_futex_and_fds() {
        for nr in [9u32, 10, 25, 28, 30, 59, 101, 157, 158, 165, 202, 246, 310, 319, 329, 425, 435, 447] {
            assert!(!X86_64_CFG.allow.contains(&nr), "x86_64 {nr} must not be unfiltered");
        }
        for nr in [98u32, 104, 117, 167, 216, 221, 222, 226, 233, 270, 279, 288, 425, 435, 447] {
            assert!(!AARCH64_CFG.allow.contains(&nr), "aarch64 {nr} must not be unfiltered");
        }
        let x86_bpf = build_seccomp_bpf_for(X86_64_CFG);
        let arm_bpf = build_seccomp_bpf_for(AARCH64_CFG);
        assert!(x86_bpf.iter().any(|f| f.k == 0xc000_003e));
        assert!(x86_bpf.iter().any(|f| f.k == 0x4000_0000));
        assert!(arm_bpf.iter().any(|f| f.k == 0xc000_00b7));
        assert!(x86_bpf.iter().any(|f| f.code == 0x35 && f.k == 3));
        assert!(x86_bpf.iter().any(|f| f.code == 0x35 && f.k == 5));
        assert!(x86_bpf.iter().any(|f| f.code == 0x35 && f.k == 11));
        assert!(arm_bpf.iter().any(|f| f.code == 0x35 && f.k == 3));
        assert!(arm_bpf.iter().any(|f| f.code == 0x35 && f.k == 5));
        assert!(arm_bpf.iter().any(|f| f.code == 0x35 && f.k == 11));
        assert!(!build_seccomp_bpf().is_empty());
    }
}
