// SPDX-License-Identifier: Apache-2.0

use super::leb128::{read_i32_leb128, read_i64_leb128, read_u32_leb128};
use super::vm_interpreter::VmState;

pub fn eval_simple_op(
    op: u8, body: &[u8], pc: &mut usize, locals: &mut [i64], stack: &mut Vec<i64>, state: &mut VmState,
) -> Result<bool, String> {
    if eval_var_and_const_op(op, body, pc, locals, stack, state)? { return Ok(true); }
    if eval_int_math_and_cmp(op, stack) { return Ok(true); }
    if eval_mem_op(op, body, pc, stack, state)? { return Ok(true); }
    if eval_float_and_conv_op(op, stack) { return Ok(true); }
    Ok(false)
}

fn eval_var_and_const_op(
    op: u8, body: &[u8], pc: &mut usize, locals: &mut [i64], stack: &mut Vec<i64>, state: &mut VmState,
) -> Result<bool, String> {
    match op {
        0x20 => { let idx = read_u32_leb128(body, pc)? as usize; stack.push(locals.get(idx).copied().unwrap_or(0)); Ok(true) }
        0x21 => { let idx = read_u32_leb128(body, pc)? as usize; if idx < locals.len() { locals[idx] = stack.pop().unwrap_or(0); } Ok(true) }
        0x23 => { let idx = read_u32_leb128(body, pc)? as usize; stack.push(state.globals.get(idx).copied().unwrap_or(0)); Ok(true) }
        0x24 => { let idx = read_u32_leb128(body, pc)? as usize; if idx < state.globals.len() { state.globals[idx] = stack.pop().unwrap_or(0); } Ok(true) }
        0x41 => { stack.push(read_i32_leb128(body, pc)? as i64); Ok(true) }
        0x42 => { stack.push(read_i64_leb128(body, pc)?); Ok(true) }
        0x1A => { stack.pop(); Ok(true) }
        0x01 => Ok(true),
        _ => Ok(false),
    }
}

fn eval_int_math_and_cmp(op: u8, stack: &mut Vec<i64>) -> bool {
    match op {
        0x6A => { let (b, a) = (stack.pop().unwrap_or(0), stack.pop().unwrap_or(0)); stack.push((a as i32).wrapping_add(b as i32) as i64); true }
        0x7C => { let (b, a) = (stack.pop().unwrap_or(0), stack.pop().unwrap_or(0)); stack.push(a.wrapping_add(b)); true }
        0x7D => { let (b, a) = (stack.pop().unwrap_or(0), stack.pop().unwrap_or(0)); stack.push(a.wrapping_sub(b)); true }
        0x7E => { let (b, a) = (stack.pop().unwrap_or(0), stack.pop().unwrap_or(0)); stack.push(a.wrapping_mul(b)); true }
        0x7F => { let (b, a) = (stack.pop().unwrap_or(0), stack.pop().unwrap_or(0)); stack.push(if b != 0 { a.wrapping_div(b) } else { 0 }); true }
        0x81 => { let (b, a) = (stack.pop().unwrap_or(0), stack.pop().unwrap_or(0)); stack.push(if b != 0 { a.wrapping_rem(b) } else { 0 }); true }
        0x50 => { let a = stack.pop().unwrap_or(0); stack.push(i64::from(a == 0)); true }
        0x46 | 0x51 => { let (b, a) = (stack.pop().unwrap_or(0), stack.pop().unwrap_or(0)); stack.push(i64::from(a == b)); true }
        0x52 => { let (b, a) = (stack.pop().unwrap_or(0), stack.pop().unwrap_or(0)); stack.push(i64::from(a != b)); true }
        0x53 => { let (b, a) = (stack.pop().unwrap_or(0), stack.pop().unwrap_or(0)); stack.push(i64::from(a < b)); true }
        0x57 => { let (b, a) = (stack.pop().unwrap_or(0), stack.pop().unwrap_or(0)); stack.push(i64::from(a <= b)); true }
        0x55 => { let (b, a) = (stack.pop().unwrap_or(0), stack.pop().unwrap_or(0)); stack.push(i64::from(a > b)); true }
        0x59 => { let (b, a) = (stack.pop().unwrap_or(0), stack.pop().unwrap_or(0)); stack.push(i64::from(a >= b)); true }
        _ => false,
    }
}

fn eval_mem_op(
    op: u8, body: &[u8], pc: &mut usize, stack: &mut Vec<i64>, state: &mut VmState,
) -> Result<bool, String> {
    match op {
        0x28 => {
            let _ = read_u32_leb128(body, pc)?;
            let off = read_u32_leb128(body, pc)? as usize;
            let a = stack.pop().unwrap_or(0) as usize + off;
            stack.push(state.read_i32(a) as i64);
            Ok(true)
        }
        0x29 => {
            let _ = read_u32_leb128(body, pc)?;
            let off = read_u32_leb128(body, pc)? as usize;
            let a = stack.pop().unwrap_or(0) as usize + off;
            stack.push(state.read_i64(a));
            Ok(true)
        }
        0x36 => {
            let _ = read_u32_leb128(body, pc)?;
            let off = read_u32_leb128(body, pc)? as usize;
            let (val, a) = (stack.pop().unwrap_or(0) as i32, stack.pop().unwrap_or(0) as usize + off);
            state.write_i32(a, val);
            Ok(true)
        }
        0x37 => {
            let _ = read_u32_leb128(body, pc)?;
            let off = read_u32_leb128(body, pc)? as usize;
            let (val, a) = (stack.pop().unwrap_or(0), stack.pop().unwrap_or(0) as usize + off);
            state.write_i64(a, val);
            Ok(true)
        }
        _ => Ok(false),
    }
}

fn eval_float_and_conv_op(op: u8, stack: &mut Vec<i64>) -> bool {
    match op {
        0x99 => { let a = f64::from_bits(stack.pop().unwrap_or(0) as u64); stack.push(a.abs().to_bits() as i64); true }
        0x9A => { let a = f64::from_bits(stack.pop().unwrap_or(0) as u64); stack.push((-a).to_bits() as i64); true }
        0x9F => { let a = f64::from_bits(stack.pop().unwrap_or(0) as u64); stack.push(f64::sqrt(a).to_bits() as i64); true }
        0xA0 => { let (b, a) = (f64::from_bits(stack.pop().unwrap_or(0) as u64), f64::from_bits(stack.pop().unwrap_or(0) as u64)); stack.push((a + b).to_bits() as i64); true }
        0xA1 => { let (b, a) = (f64::from_bits(stack.pop().unwrap_or(0) as u64), f64::from_bits(stack.pop().unwrap_or(0) as u64)); stack.push((a - b).to_bits() as i64); true }
        0xA2 => { let (b, a) = (f64::from_bits(stack.pop().unwrap_or(0) as u64), f64::from_bits(stack.pop().unwrap_or(0) as u64)); stack.push((a * b).to_bits() as i64); true }
        0xA3 => { let (b, a) = (f64::from_bits(stack.pop().unwrap_or(0) as u64), f64::from_bits(stack.pop().unwrap_or(0) as u64)); stack.push((a / b).to_bits() as i64); true }
        0x61 => { let (b, a) = (f64::from_bits(stack.pop().unwrap_or(0) as u64), f64::from_bits(stack.pop().unwrap_or(0) as u64)); stack.push(i64::from(a == b)); true }
        0x62 => { let (b, a) = (f64::from_bits(stack.pop().unwrap_or(0) as u64), f64::from_bits(stack.pop().unwrap_or(0) as u64)); stack.push(i64::from(a != b)); true }
        0x63 => { let (b, a) = (f64::from_bits(stack.pop().unwrap_or(0) as u64), f64::from_bits(stack.pop().unwrap_or(0) as u64)); stack.push(i64::from(a < b)); true }
        0x64 => { let (b, a) = (f64::from_bits(stack.pop().unwrap_or(0) as u64), f64::from_bits(stack.pop().unwrap_or(0) as u64)); stack.push(i64::from(a > b)); true }
        0x65 => { let (b, a) = (f64::from_bits(stack.pop().unwrap_or(0) as u64), f64::from_bits(stack.pop().unwrap_or(0) as u64)); stack.push(i64::from(a <= b)); true }
        0x66 => { let (b, a) = (f64::from_bits(stack.pop().unwrap_or(0) as u64), f64::from_bits(stack.pop().unwrap_or(0) as u64)); stack.push(i64::from(a >= b)); true }
        0xAC => { let a = stack.pop().unwrap_or(0) as u32 as i64; stack.push(a); true }
        0xA7 => { let a = stack.pop().unwrap_or(0) as i32 as i64; stack.push(a); true }
        0xB0 => { let a = f64::from_bits(stack.pop().unwrap_or(0) as u64); stack.push(a as i64); true }
        0xB7 | 0xB9 => { let a = stack.pop().unwrap_or(0) as f64; stack.push(a.to_bits() as i64); true }
        0xBD | 0xBF => true,
        _ => false,
    }
}
