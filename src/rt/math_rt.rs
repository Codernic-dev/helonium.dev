// SPDX-License-Identifier: Apache-2.0

use crate::rt::ffi::read_arg;

pub fn dispatch(op: u64, args_ptr: usize) -> u64 {
    if (390..=402).contains(&op) {
        return dispatch_f64(op, args_ptr);
    }
    dispatch_f32(op, args_ptr)
}

fn dispatch_f64(op: u64, args_ptr: usize) -> u64 {
    let a = f64::from_bits(read_arg(args_ptr, 0));
    let b = f64::from_bits(read_arg(args_ptr, 1));
    let c = f64::from_bits(read_arg(args_ptr, 2));
    let res = match op {
        390 => a.sin(),
        391 => a.cos(),
        392 => a.tan(),
        393 => a.exp(),
        394 => a.ln(),
        395 => a.floor(),
        396 => a.ceil(),
        397 => a.round(),
        398 => a.powf(b),
        399 => a.atan2(b),
        400 => a.min(b),
        401 => a.max(b),
        402 => if b <= c { a.clamp(b, c) } else { a },
        _ => 0.0,
    };
    res.to_bits()
}

fn dispatch_f32(op: u64, args_ptr: usize) -> u64 {
    let a = f32::from_bits(read_arg(args_ptr, 0) as u32);
    let b = f32::from_bits(read_arg(args_ptr, 1) as u32);
    let c = f32::from_bits(read_arg(args_ptr, 2) as u32);
    let res = match op {
        403 => a.sin(),
        404 => a.cos(),
        405 => a.tan(),
        406 => a.exp(),
        407 => a.ln(),
        408 => a.floor(),
        409 => a.ceil(),
        410 => a.round(),
        411 => a.powf(b),
        412 => a.atan2(b),
        413 => a.min(b),
        414 => a.max(b),
        415 => if b <= c { a.clamp(b, c) } else { a },
        _ => 0.0,
    };
    u64::from(res.to_bits())
}
