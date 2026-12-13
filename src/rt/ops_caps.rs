// SPDX-License-Identifier: Apache-2.0

use std::cell::Cell;

thread_local! {
    static ALLOWED_SUBSYSTEMS_MASK: Cell<u32> = const { Cell::new(u32::MAX) };
}

pub fn set_allowed_rt_mask(mask: u32) {
    ALLOWED_SUBSYSTEMS_MASK.with(|c| c.set(mask));
}

pub fn get_allowed_rt_mask() -> u32 {
    ALLOWED_SUBSYSTEMS_MASK.with(|c| c.get())
}

pub fn is_op_allowed_by_mask(op: u32, allowed_mask: u32) -> bool {
    let req = match op {
        24 => crate::coc::CAP_SYS,
        25 | 26 => crate::coc::CAP_STDIO,
        27 | 30..=39 => crate::coc::CAP_FS,
        60..=79 => crate::coc::CAP_DB,
        80..=99 => crate::coc::CAP_NET,
        100..=101 => crate::coc::CAP_TIME,
        102 => crate::coc::CAP_SYS,
        120..=125 | 140..=145 | 153..=155 => crate::coc::CAP_AI,
        150 => crate::coc::CAP_SYS,
        156 | 160..=162 | 167..=168 | 385 => crate::coc::CAP_FFI,
        190..=198 => crate::coc::CAP_UI,
        260..=261 => crate::coc::CAP_FS,
        270..=279 => crate::coc::CAP_SYS,
        311 => crate::coc::CAP_RNG,
        320 | 328..=331 => crate::coc::CAP_NET,
        340..=344 | 347..=349 | 352..=355 => crate::coc::CAP_DB,
        360..=362 => crate::coc::CAP_TIME,
        365 => crate::coc::CAP_RNG,
        366 => crate::coc::CAP_TIME | crate::coc::CAP_RNG,
        368..=370 => crate::coc::CAP_STDIO,
        376..=378 => crate::coc::CAP_FS,
        379..=383 => crate::coc::CAP_SYS,
        420..=423 => crate::coc::CAP_SYS,
        430..=434 => crate::coc::CAP_GPU,
        490 => crate::coc::CAP_SYS,
        510..=518 | 531..=537 | 580..=588 => crate::coc::CAP_NET,
        542..=545 | 596..=601 | 605 => crate::coc::CAP_DB,
        _ => 0,
    };
    req == 0 || (allowed_mask & req) == req
}
