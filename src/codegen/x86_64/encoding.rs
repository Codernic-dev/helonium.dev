// SPDX-License-Identifier: Apache-2.0

#[inline]
pub fn emit_call_placeholder(code: &mut Vec<u8>) -> usize {
    code.push(0xe8);
    let pos = code.len();
    code.extend_from_slice(&[0, 0, 0, 0]);
    pos
}

#[inline]
pub fn emit_jmp_placeholder(code: &mut Vec<u8>) -> usize {
    code.push(0xe9);
    let pos = code.len();
    code.extend_from_slice(&[0, 0, 0, 0]);
    pos
}

pub fn emit_jump_or_branch(
    inst: &crate::ir::Inst,
    code: &mut Vec<u8>,
    local_stack_bytes: u32,
    pending: &mut Vec<super::blob::PendingLbl>,
) -> bool {
    match inst {
        crate::ir::Inst::Jump(lbl) => {
            let dpos = emit_jmp_placeholder(code);
            pending.push(super::blob::PendingLbl { disp_pos: dpos, label_id: lbl.0 });
            true
        }
        crate::ir::Inst::Branch { cond, then_lbl, else_lbl } => {
            super::regalloc_x64::emit_load_vreg_x64(code, local_stack_bytes, 0, *cond);
            code.extend_from_slice(&[0x48, 0x85, 0xc0]);
            code.extend_from_slice(&[0x0f, 0x85]);
            let d_then = code.len();
            code.extend_from_slice(&[0, 0, 0, 0]);
            pending.push(super::blob::PendingLbl { disp_pos: d_then, label_id: then_lbl.0 });
            let d_else = emit_jmp_placeholder(code);
            pending.push(super::blob::PendingLbl { disp_pos: d_else, label_id: else_lbl.0 });
            true
        }
        _ => false,
    }
}

fn push_call_stack_args(
    code: &mut Vec<u8>,
    local_stack_bytes: u32,
    args: &[crate::ir::VReg],
) -> bool {
    let stack_args = args.len().saturating_sub(4);
    let pad_push = stack_args % 2 == 1;
    if pad_push {
        code.extend_from_slice(&[0x6a, 0x00]);
    }
    for i in (4..args.len()).rev() {
        super::regalloc_x64::emit_load_vreg_x64(code, local_stack_bytes, 0, args[i]);
        code.push(0x50);
    }
    pad_push
}

fn load_call_reg_args(code: &mut Vec<u8>, local_stack_bytes: u32, args: &[crate::ir::VReg]) {
    let regs = [1u8, 2, 8, 9];
    for (i, &av) in args.iter().take(4).enumerate() {
        super::regalloc_x64::emit_load_vreg_x64(code, local_stack_bytes, regs[i], av);
    }
}

pub fn emit_call_inst(
    code: &mut Vec<u8>,
    local_stack_bytes: u32,
    fixups: &mut Vec<super::blob::Fixup>,
    dst: Option<crate::ir::VReg>,
    func: crate::ir::FuncId,
    args: &[crate::ir::VReg],
) {
    let stack_args = args.len().saturating_sub(4);
    let pad_push = push_call_stack_args(code, local_stack_bytes, args);
    load_call_reg_args(code, local_stack_bytes, args);
    let cdisp = emit_call_placeholder(code);
    fixups.push(super::blob::Fixup::FuncCall { disp_pos: cdisp, func_idx: func.0 as usize });
    let cleanup = ((stack_args + usize::from(pad_push)) * 8) as u32;
    if cleanup > 0 {
        code.extend_from_slice(&[0x48, 0x81, 0xc4]);
        code.extend_from_slice(&cleanup.to_le_bytes());
    }
    if let Some(d) = dst {
        super::regalloc_x64::emit_store_vreg_x64(code, local_stack_bytes, d, 0);
    }
}

pub fn emit_call_pair_inst(
    code: &mut Vec<u8>,
    local_stack_bytes: u32,
    fixups: &mut Vec<super::blob::Fixup>,
    dsts: (crate::ir::VReg, crate::ir::VReg),
    func: crate::ir::FuncId,
    args: &[crate::ir::VReg],
) {
    emit_call_inst(code, local_stack_bytes, fixups, Some(dsts.0), func, args);
    super::regalloc_x64::emit_store_vreg_x64(code, local_stack_bytes, dsts.1, 2);
}

pub fn emit_call_indirect_inst(
    code: &mut Vec<u8>,
    local_stack_bytes: u32,
    dst: Option<crate::ir::VReg>,
    fn_ptr: crate::ir::VReg,
    args: &[crate::ir::VReg],
) {
    let stack_args = args.len().saturating_sub(4);
    let pad_push = push_call_stack_args(code, local_stack_bytes, args);
    load_call_reg_args(code, local_stack_bytes, args);
    super::regalloc_x64::emit_load_vreg_x64(code, local_stack_bytes, 0, fn_ptr);
    code.extend_from_slice(&[0xff, 0xd0]);
    let cleanup = ((stack_args + usize::from(pad_push)) * 8) as u32;
    if cleanup > 0 {
        code.extend_from_slice(&[0x48, 0x81, 0xc4]);
        code.extend_from_slice(&cleanup.to_le_bytes());
    }
    if let Some(d) = dst {
        super::regalloc_x64::emit_store_vreg_x64(code, local_stack_bytes, d, 0);
    }
}

pub fn emit_closure_ctrl_x64(
    inst: &crate::ir::Inst,
    code: &mut Vec<u8>,
    local_stack_bytes: u32,
    fixups: &mut Vec<super::blob::Fixup>,
    tramp_off: usize,
) -> bool {
    match inst {
        crate::ir::Inst::CallIndirect { dst, fn_ptr, args } => {
            emit_call_indirect_inst(code, local_stack_bytes, *dst, *fn_ptr, args);
            true
        }
        crate::ir::Inst::LoadFuncAddr { dst, func } => {
            code.extend_from_slice(&[0x48, 0x8d, 0x05]);
            let disp_pos = code.len();
            code.extend_from_slice(&[0, 0, 0, 0]);
            fixups.push(super::blob::Fixup::FuncCall { disp_pos, func_idx: func.0 as usize });
            super::regalloc_x64::emit_store_vreg_x64(code, local_stack_bytes, *dst, 0);
            true
        }
        crate::ir::Inst::TrampAddr { dst } => {
            code.extend_from_slice(&[0x48, 0x8d, 0x05]);
            let disp_pos = code.len();
            code.extend_from_slice(&[0, 0, 0, 0]);
            fixups.push(super::blob::Fixup::Rel32 { disp_pos, target_off: tramp_off });
            super::regalloc_x64::emit_store_vreg_x64(code, local_stack_bytes, *dst, 0);
            true
        }
        _ => false,
    }
}
