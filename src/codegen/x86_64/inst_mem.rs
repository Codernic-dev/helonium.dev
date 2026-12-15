// SPDX-License-Identifier: Apache-2.0

use super::blob::Fixup;
use super::encoding::{emit_call_placeholder, emit_jmp_placeholder};
use super::regalloc_x64::{emit_load_vreg_x64, emit_restore_callee_x64};
use crate::ir::VReg;

#[inline]
pub fn vreg_disp(local_stack_bytes: u32, v: VReg) -> i32 {
    -(local_stack_bytes as i32) - ((v.0 as i32 + 1) * 8)
}

#[inline]
pub fn emit_load_rbp_rax(code: &mut Vec<u8>, disp: i32) {
    code.extend_from_slice(&[0x48, 0x8b, 0x85]);
    code.extend_from_slice(&disp.to_le_bytes());
}

#[inline]
pub fn emit_load_rbp_rcx(code: &mut Vec<u8>, disp: i32) {
    code.extend_from_slice(&[0x48, 0x8b, 0x8d]);
    code.extend_from_slice(&disp.to_le_bytes());
}

#[inline]
pub fn emit_store_rbp_rax(code: &mut Vec<u8>, disp: i32) {
    code.extend_from_slice(&[0x48, 0x89, 0x85]);
    code.extend_from_slice(&disp.to_le_bytes());
}

#[inline]
pub fn emit_store_rbp_rcx(code: &mut Vec<u8>, disp: i32) {
    code.extend_from_slice(&[0x48, 0x89, 0x8d]);
    code.extend_from_slice(&disp.to_le_bytes());
}

pub fn emit_print_str_inst(
    code: &mut Vec<u8>,
    local_stack_bytes: u32,
    fixups: &mut Vec<Fixup>,
    write_off: usize,
    nl_str_id: u32,
    ptr: VReg,
    len: VReg,
    newline: bool,
) {
    emit_load_vreg_x64(code, local_stack_bytes, 1, ptr);
    emit_load_vreg_x64(code, local_stack_bytes, 2, len);
    let cw = emit_call_placeholder(code);
    fixups.push(Fixup::Rel32 { disp_pos: cw, target_off: write_off });
    if newline {
        code.extend_from_slice(&[0x48, 0x8d, 0x0d]);
        let d_nl = code.len();
        code.extend_from_slice(&[0, 0, 0, 0]);
        fixups.push(Fixup::StrRip { disp_pos: d_nl, str_id: nl_str_id });
        code.extend_from_slice(&[0xba, 1, 0, 0, 0]);
        let cwn = emit_call_placeholder(code);
        fixups.push(Fixup::Rel32 { disp_pos: cwn, target_off: write_off });
    }
}

pub fn compile_print_inst(
    inst: &crate::ir::Inst,
    code: &mut Vec<u8>,
    local_stack_bytes: u32,
    fixups: &mut Vec<Fixup>,
    print_i64_off: usize,
    print_bool_off: usize,
) -> bool {
    match inst {
        crate::ir::Inst::PrintInt { val, newline } => {
            emit_load_vreg_x64(code, local_stack_bytes, 1, *val);
            code.extend_from_slice(&[0xba, u8::from(*newline), 0, 0, 0]);
            let cdisp = emit_call_placeholder(code);
            fixups.push(Fixup::Rel32 { disp_pos: cdisp, target_off: print_i64_off });
            true
        }
        crate::ir::Inst::PrintBool { val, newline } => {
            emit_load_vreg_x64(code, local_stack_bytes, 1, *val);
            code.extend_from_slice(&[0xba, u8::from(*newline), 0, 0, 0]);
            let cdisp = emit_call_placeholder(code);
            fixups.push(Fixup::Rel32 { disp_pos: cdisp, target_off: print_bool_off });
            true
        }
        _ => false,
    }
}

pub fn compile_terminal_inst(
    inst: &crate::ir::Inst,
    code: &mut Vec<u8>,
    local_stack_bytes: u32,
    fixups: &mut Vec<Fixup>,
    write_off: usize,
    nl_str_id: u32,
    exit_off: usize,
) {
    match inst {
        crate::ir::Inst::PrintStr { ptr, len, newline } => {
            emit_print_str_inst(code, local_stack_bytes, fixups, write_off, nl_str_id, *ptr, *len, *newline);
        }
        crate::ir::Inst::Exit { code: c } => {
            emit_load_vreg_x64(code, local_stack_bytes, 1, *c);
            let jdisp = emit_jmp_placeholder(code);
            fixups.push(Fixup::Rel32 { disp_pos: jdisp, target_off: exit_off });
        }
        crate::ir::Inst::Ret { val } => {
            if let Some(v) = val {
                emit_load_vreg_x64(code, local_stack_bytes, 0, *v);
            }
            emit_restore_callee_x64(code);
        }
        crate::ir::Inst::RetPair { v0, v1 } => {
            emit_load_vreg_x64(code, local_stack_bytes, 0, *v0);
            emit_load_vreg_x64(code, local_stack_bytes, 2, *v1);
            emit_restore_callee_x64(code);
        }
        _ => {}
    }
}
