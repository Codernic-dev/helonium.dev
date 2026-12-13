// SPDX-License-Identifier: Apache-2.0

use super::blob::Fixup;
use super::regalloc_x64::{emit_load_vreg_x64, emit_store_vreg_x64};
use crate::ir::{FuncId, RtOp, VReg};

fn pass_rt_call_args(code: &mut Vec<u8>, is_windows: bool, op: u32) {
    if is_windows {
        code.push(0xb9);
        code.extend_from_slice(&op.to_le_bytes());
        code.extend_from_slice(&[0x4c, 0x89, 0xd2]);
        code.extend_from_slice(&[0x4d, 0x89, 0xd8]);
    } else {
        code.push(0xbf);
        code.extend_from_slice(&op.to_le_bytes());
        code.extend_from_slice(&[0x4c, 0x89, 0xd6]);
        code.extend_from_slice(&[0x4c, 0x89, 0xda]);
    }
}

fn prepare_rt_call_stack(
    code: &mut Vec<u8>,
    local_stack_bytes: u32,
    args: &[VReg],
    ret_slots: u32,
    dst: Option<VReg>,
) -> u32 {
    let args_slots = args.len().max(1);
    let total_slots = (4 + args_slots + 2 + 1) & !1;
    let alloc_bytes = (total_slots * 8) as u32;
    code.extend_from_slice(&[0x48, 0x81, 0xec]);
    code.extend_from_slice(&alloc_bytes.to_le_bytes());

    for (k, &av) in args.iter().enumerate() {
        emit_load_vreg_x64(code, local_stack_bytes, 0, av);
        let rsp_off = (32 + k * 8) as u32;
        code.extend_from_slice(&[0x48, 0x89, 0x84, 0x24]);
        code.extend_from_slice(&rsp_off.to_le_bytes());
    }
    code.extend_from_slice(&[0x4c, 0x8d, 0x94, 0x24]);
    code.extend_from_slice(&32u32.to_le_bytes());

    if ret_slots >= 2 {
        if let Some(d) = dst { emit_load_vreg_x64(code, local_stack_bytes, 11, d); }
        else { code.extend_from_slice(&[0x4d, 0x31, 0xdb]); }
    } else {
        let rets_off = (32 + args_slots * 8) as u32;
        code.extend_from_slice(&[0x4c, 0x8d, 0x9c, 0x24]);
        code.extend_from_slice(&rets_off.to_le_bytes());
    }
    alloc_bytes
}

pub fn emit_rt_call_inst(
    code: &mut Vec<u8>,
    local_stack_bytes: u32,
    fixups: &mut Vec<Fixup>,
    is_windows: bool,
    op: u32,
    args: &[VReg],
    ret_slots: u32,
    dst: Option<VReg>,
) {
    if !is_windows {
        code.push(0x57);
        code.push(0x56);
    }
    let alloc_bytes = prepare_rt_call_stack(code, local_stack_bytes, args, ret_slots, dst);
    pass_rt_call_args(code, is_windows, op);
    code.extend_from_slice(&[0xff, 0x15]);
    let d_rt = code.len();
    code.extend_from_slice(&[0, 0, 0, 0]);
    fixups.push(Fixup::Rel32 { disp_pos: d_rt, target_off: 0 });
    code.extend_from_slice(&[0x48, 0x81, 0xc4]);
    code.extend_from_slice(&alloc_bytes.to_le_bytes());
    if !is_windows {
        code.push(0x5e);
        code.push(0x5f);
    }
    if ret_slots == 1 {
        if let Some(d) = dst {
            emit_store_vreg_x64(code, local_stack_bytes, d, 0);
        }
    }
}

fn fill_spawn_header(
    code: &mut Vec<u8>,
    fixups: &mut Vec<Fixup>,
    tramp_off: usize,
    func: FuncId,
    meta: (bool, u32, u64),
) {
    code.extend_from_slice(&[0x48, 0x8d, 0x05]);
    let d_tr = code.len();
    code.extend_from_slice(&[0, 0, 0, 0]);
    fixups.push(Fixup::Rel32 { disp_pos: d_tr, target_off: tramp_off });
    code.extend_from_slice(&[0x48, 0x89, 0x84, 0x24]);
    code.extend_from_slice(&32u32.to_le_bytes());

    code.extend_from_slice(&[0x48, 0x8d, 0x05]);
    let d_fn = code.len();
    code.extend_from_slice(&[0, 0, 0, 0]);
    fixups.push(Fixup::FuncCall { disp_pos: d_fn, func_idx: func.0 as usize });
    code.extend_from_slice(&[0x48, 0x89, 0x84, 0x24]);
    code.extend_from_slice(&40u32.to_le_bytes());

    for (slot_i, val64) in [u64::from(meta.0), meta.1 as u64, meta.2].into_iter().enumerate() {
        code.extend_from_slice(&[0x48, 0xb8]);
        code.extend_from_slice(&val64.to_le_bytes());
        let off = (48 + slot_i * 8) as u32;
        code.extend_from_slice(&[0x48, 0x89, 0x84, 0x24]);
        code.extend_from_slice(&off.to_le_bytes());
    }
}

fn invoke_spawn_rt(
    code: &mut Vec<u8>,
    fixups: &mut Vec<Fixup>,
    is_windows: bool,
    alloc_bytes: u32,
) {
    let op_val = RtOp::AsyncSpawn as u32;
    if is_windows {
        code.push(0xb9);
        code.extend_from_slice(&op_val.to_le_bytes());
        code.extend_from_slice(&[0x4c, 0x89, 0xd2]);
        code.extend_from_slice(&[0x4d, 0x89, 0xd8]);
    } else {
        code.push(0xbf);
        code.extend_from_slice(&op_val.to_le_bytes());
        code.extend_from_slice(&[0x4c, 0x89, 0xd6]);
        code.extend_from_slice(&[0x4c, 0x89, 0xda]);
    }
    code.extend_from_slice(&[0xff, 0x15]);
    let d_rt = code.len();
    code.extend_from_slice(&[0, 0, 0, 0]);
    fixups.push(Fixup::Rel32 { disp_pos: d_rt, target_off: 0 });
    code.extend_from_slice(&[0x48, 0x81, 0xc4]);
    code.extend_from_slice(&alloc_bytes.to_le_bytes());
    if !is_windows {
        code.push(0x5e);
        code.push(0x5f);
    }
}

pub fn emit_spawn_inst(
    code: &mut Vec<u8>,
    local_stack_bytes: u32,
    fixups: &mut Vec<Fixup>,
    is_windows: bool,
    tramp_off: usize,
    dst: VReg,
    func: FuncId,
    meta: (bool, u32, u64),
    flat_args: &[VReg],
) {
    if !is_windows {
        code.push(0x57);
        code.push(0x56);
    }
    let args_slots = 5 + flat_args.len();
    let total_slots = (4 + args_slots + 2 + 1) & !1;
    let alloc_bytes = (total_slots * 8) as u32;
    code.extend_from_slice(&[0x48, 0x81, 0xec]);
    code.extend_from_slice(&alloc_bytes.to_le_bytes());

    fill_spawn_header(code, fixups, tramp_off, func, meta);

    for (k, &av) in flat_args.iter().enumerate() {
        emit_load_vreg_x64(code, local_stack_bytes, 0, av);
        let off = (32 + (5 + k) * 8) as u32;
        code.extend_from_slice(&[0x48, 0x89, 0x84, 0x24]);
        code.extend_from_slice(&off.to_le_bytes());
    }
    code.extend_from_slice(&[0x4c, 0x8d, 0x94, 0x24]);
    code.extend_from_slice(&32u32.to_le_bytes());
    let rets_off = (32 + args_slots * 8) as u32;
    code.extend_from_slice(&[0x4c, 0x8d, 0x9c, 0x24]);
    code.extend_from_slice(&rets_off.to_le_bytes());

    invoke_spawn_rt(code, fixups, is_windows, alloc_bytes);
    emit_store_vreg_x64(code, local_stack_bytes, dst, 0);
}
