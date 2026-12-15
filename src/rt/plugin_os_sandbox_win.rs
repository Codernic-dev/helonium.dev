// SPDX-License-Identifier: Apache-2.0

pub(super) const JOB_LIMIT_PROCESS_TIME: u32 = 0x0000_0002;
pub(super) const JOB_LIMIT_ACTIVE_PROCESS: u32 = 0x0000_0008;
pub(super) const JOB_LIMIT_PROCESS_MEMORY: u32 = 0x0000_0100;
pub(super) const JOB_LIMIT_DIE_ON_UNHANDLED_EXCEPTION: u32 = 0x0000_0400;
pub(super) const JOB_LIMIT_KILL_ON_JOB_CLOSE: u32 = 0x0000_2000;
pub(super) const JOB_UILIMIT_ALL: u32 = 0x0000_00FF;
pub(super) const PROCESS_DYNAMIC_CODE_POLICY: i32 = 2;
pub(super) const DYNAMIC_CODE_PROHIBIT: u32 = 0x0000_0001;
pub(super) const PROCESS_STRICT_HANDLE_CHECK_POLICY: i32 = 3;
pub(super) const STRICT_HANDLE_CHECK_FLAGS: u32 = 0x0000_0003;
pub(super) const PROCESS_SYSTEM_CALL_DISABLE_POLICY: i32 = 4;
pub(super) const DISALLOW_WIN32K_SYSTEM_CALLS: u32 = 0x0000_0001;
pub(super) const PROCESS_EXTENSION_POINT_DISABLE_POLICY: i32 = 6;
pub(super) const DISABLE_EXTENSION_POINTS: u32 = 0x0000_0001;
pub(super) const PROCESS_IMAGE_LOAD_POLICY: i32 = 10;
pub(super) const IMAGE_LOAD_HARDENING_FLAGS: u32 = 0x0000_0003;
pub(super) const PROCESS_FONT_DISABLE_POLICY: i32 = 12;
pub(super) const DISABLE_NONSYSTEM_FONTS: u32 = 0x0000_0001;
pub(super) const PROCESS_CHILD_PROCESS_POLICY: i32 = 14;
pub(super) const NO_CHILD_PROCESS_CREATION: u32 = 0x0000_0001;
pub(super) const WIN_ERROR_ACCESS_DENIED: i32 = 5;
pub(super) const WIN_ERROR_NOT_SUPPORTED: i32 = 50;
pub(super) const WIN_ERROR_INVALID_PARAMETER: i32 = 87;

pub(super) const WIN_MITIGATION_POLICIES: &[(i32, u32)] = &[
    (PROCESS_DYNAMIC_CODE_POLICY, DYNAMIC_CODE_PROHIBIT),
    (PROCESS_STRICT_HANDLE_CHECK_POLICY, STRICT_HANDLE_CHECK_FLAGS),
    (PROCESS_SYSTEM_CALL_DISABLE_POLICY, DISALLOW_WIN32K_SYSTEM_CALLS),
    (PROCESS_EXTENSION_POINT_DISABLE_POLICY, DISABLE_EXTENSION_POINTS),
    (PROCESS_IMAGE_LOAD_POLICY, IMAGE_LOAD_HARDENING_FLAGS),
    (PROCESS_FONT_DISABLE_POLICY, DISABLE_NONSYSTEM_FONTS),
    (PROCESS_CHILD_PROCESS_POLICY, NO_CHILD_PROCESS_CREATION),
];

pub(super) fn should_fail_win_mitigation(policy: i32, err: Option<i32>) -> bool {
    if policy == PROCESS_DYNAMIC_CODE_POLICY {
        return !matches!(err, Some(WIN_ERROR_ACCESS_DENIED) | Some(WIN_ERROR_INVALID_PARAMETER));
    }
    if policy == PROCESS_IMAGE_LOAD_POLICY {
        return !matches!(err, Some(WIN_ERROR_NOT_SUPPORTED) | Some(WIN_ERROR_INVALID_PARAMETER));
    }
    let is_critical = policy == PROCESS_CHILD_PROCESS_POLICY;
    !matches!(err, Some(WIN_ERROR_NOT_SUPPORTED)) || is_critical
}

pub(super) const JOB_LIMIT_FLAGS: u32 = JOB_LIMIT_PROCESS_TIME
    | JOB_LIMIT_ACTIVE_PROCESS
    | JOB_LIMIT_PROCESS_MEMORY
    | JOB_LIMIT_DIE_ON_UNHANDLED_EXCEPTION
    | JOB_LIMIT_KILL_ON_JOB_CLOSE;

#[repr(C)]
pub(super) struct WinJobTimeAndFlags {
    pub(super) per_proc_user_time: i64,
    pub(super) per_job_user_time: i64,
    pub(super) limit_flags: u32,
}

#[repr(C)]
pub(super) struct WinJobWorkingSet {
    pub(super) min_ws: usize,
    pub(super) max_ws: usize,
    pub(super) active_proc_limit: u32,
}

#[repr(C)]
pub(super) struct WinJobAffinitySched {
    pub(super) affinity: usize,
    pub(super) prio: u32,
    pub(super) sched: u32,
}

#[repr(C)]
pub(super) struct WinJobBasic {
    pub(super) time: WinJobTimeAndFlags,
    pub(super) ws: WinJobWorkingSet,
    pub(super) sched: WinJobAffinitySched,
}

#[repr(C)]
pub(super) struct WinJobExtended {
    pub(super) basic: WinJobBasic,
    pub(super) io_counters: [u64; 6],
    pub(super) proc_mem: usize,
    pub(super) job_mem: usize,
    pub(super) peak_proc_mem: usize,
    pub(super) peak_job_mem: usize,
}

#[repr(C)]
pub(super) struct WinJobUiRestrictions {
    pub(super) ui_restrictions_class: u32,
}

pub(super) fn build_win_job_ui_restrictions() -> WinJobUiRestrictions {
    WinJobUiRestrictions { ui_restrictions_class: JOB_UILIMIT_ALL }
}

pub(super) fn build_win_job_extended(max_ticks: i64, max_bytes: i64) -> WinJobExtended {
    let cpu_secs = (max_ticks.max(1) / 500_000).clamp(2, 30);
    let mem = (384usize * 1024 * 1024)
        .saturating_add((max_bytes.max(0) as u64).clamp(16 * 1024 * 1024, 512 * 1024 * 1024) as usize);
    WinJobExtended {
        basic: WinJobBasic {
            time: WinJobTimeAndFlags {
                per_proc_user_time: cpu_secs.saturating_mul(10_000_000),
                per_job_user_time: 0,
                limit_flags: JOB_LIMIT_FLAGS,
            },
            ws: WinJobWorkingSet { min_ws: 0, max_ws: 0, active_proc_limit: 1 },
            sched: WinJobAffinitySched { affinity: 0, prio: 0, sched: 0 },
        },
        io_counters: [0; 6],
        proc_mem: mem,
        job_mem: 0,
        peak_proc_mem: 0,
        peak_job_mem: 0,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn windows_job_object_flags_and_bounds_enforce_isolation() {
        assert_eq!(std::mem::size_of::<WinJobBasic>(), 64);
        assert_eq!(std::mem::size_of::<WinJobExtended>(), 144);
        assert_eq!(std::mem::size_of::<WinJobUiRestrictions>(), 4);
        assert_eq!(build_win_job_ui_restrictions().ui_restrictions_class, JOB_UILIMIT_ALL);
        assert_eq!(PROCESS_DYNAMIC_CODE_POLICY, 2);
        assert_eq!(DYNAMIC_CODE_PROHIBIT, 1);
        assert_eq!(WIN_MITIGATION_POLICIES.len(), 7);
        assert!(WIN_MITIGATION_POLICIES.contains(&(PROCESS_STRICT_HANDLE_CHECK_POLICY, STRICT_HANDLE_CHECK_FLAGS)));
        assert!(WIN_MITIGATION_POLICIES.contains(&(PROCESS_SYSTEM_CALL_DISABLE_POLICY, DISALLOW_WIN32K_SYSTEM_CALLS)));
        assert!(WIN_MITIGATION_POLICIES.contains(&(PROCESS_EXTENSION_POINT_DISABLE_POLICY, DISABLE_EXTENSION_POINTS)));
        assert!(WIN_MITIGATION_POLICIES.contains(&(PROCESS_IMAGE_LOAD_POLICY, IMAGE_LOAD_HARDENING_FLAGS)));
        assert!(WIN_MITIGATION_POLICIES.contains(&(PROCESS_FONT_DISABLE_POLICY, DISABLE_NONSYSTEM_FONTS)));
        assert!(WIN_MITIGATION_POLICIES.contains(&(PROCESS_CHILD_PROCESS_POLICY, NO_CHILD_PROCESS_CREATION)));
        assert!(should_fail_win_mitigation(PROCESS_DYNAMIC_CODE_POLICY, Some(WIN_ERROR_NOT_SUPPORTED)));
        assert!(should_fail_win_mitigation(PROCESS_CHILD_PROCESS_POLICY, Some(WIN_ERROR_NOT_SUPPORTED)));
        assert!(!should_fail_win_mitigation(PROCESS_FONT_DISABLE_POLICY, Some(WIN_ERROR_NOT_SUPPORTED)));
        assert!(should_fail_win_mitigation(PROCESS_FONT_DISABLE_POLICY, Some(5)));
        let info = build_win_job_extended(1_000_000, 64 * 1024 * 1024);
        assert_eq!(info.basic.ws.active_proc_limit, 1);
        assert_eq!(info.basic.time.per_proc_user_time, 20_000_000);
        assert_eq!(info.proc_mem, (384 + 64) * 1024 * 1024);
        assert_ne!(info.basic.time.limit_flags & JOB_LIMIT_PROCESS_TIME, 0);
        assert_ne!(info.basic.time.limit_flags & JOB_LIMIT_ACTIVE_PROCESS, 0);
        assert_ne!(info.basic.time.limit_flags & JOB_LIMIT_PROCESS_MEMORY, 0);
        assert_ne!(info.basic.time.limit_flags & JOB_LIMIT_DIE_ON_UNHANDLED_EXCEPTION, 0);
        assert_ne!(info.basic.time.limit_flags & JOB_LIMIT_KILL_ON_JOB_CLOSE, 0);
    }
}
