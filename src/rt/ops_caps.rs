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
        1..=17 | 20..=23 | 40..=59 | 126..=130 | 150 | 152 => 0,
        163..=166 | 169..=186 | 200..=259 | 262..=269 | 280..=295 => 0,
        300..=310 | 312..=313 | 321..=327 | 345..=346 | 350..=351 => 0,
        363..=364 | 367 | 371..=375 | 384 | 390..=415 | 435..=457 => 0,
        480..=489 | 491..=509 | 520..=530 | 538..=541 | 546..=557 | 570..=577 => 0,
        602..=604 | 610..=614 | 620..=623 => 0,
        24 => crate::coc::CAP_SYS,
        25 | 26 => crate::coc::CAP_STDIO,
        27 | 30..=39 | 260..=261 | 376..=378 => crate::coc::CAP_FS,
        60..=79 | 340..=344 | 347..=349 | 352..=355 | 542..=545 | 596..=601 | 605 => crate::coc::CAP_DB,
        80..=99 | 320 | 328..=331 | 510..=518 | 531..=537 | 580..=589 => crate::coc::CAP_NET,
        100..=101 | 360..=362 => crate::coc::CAP_TIME,
        102..=109 => crate::coc::CAP_SYS,
        120..=125 | 140..=145 | 153..=155 => crate::coc::CAP_AI,
        151 | 270..=279 | 379..=383 | 420..=423 | 490 => crate::coc::CAP_SYS,
        156 | 160..=162 | 167..=168 | 385 => crate::coc::CAP_FFI,
        190..=198 => crate::coc::CAP_UI,
        311 | 365 => crate::coc::CAP_RNG,
        366 => crate::coc::CAP_TIME | crate::coc::CAP_RNG,
        368..=370 => crate::coc::CAP_STDIO,
        430..=434 | 460..=478 => crate::coc::CAP_GPU,
        _ => return allowed_mask == u32::MAX,
    };
    req == 0 || (allowed_mask & req) == req
}
