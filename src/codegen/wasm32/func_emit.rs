// SPDX-License-Identifier: Apache-2.0

use crate::codegen::Target;
use crate::ir::{Inst, IrFunc, VReg};
use super::inst_emit::{emit_inst, EmitCtx};
use super::leb128::{write_i32_leb128, write_i64_leb128, write_u32_leb128};
use super::sections::VAL_I32;

pub fn emit_func_body(
    func: &IrFunc,
    target: Target,
    str_offsets: &[u32],
    func_idx_map: &[u32],
    import_indices: (u32, u32, &[u32]),
    has_ret: bool,
    out: &mut Vec<u8>,
) {
    let mut code = Vec::with_capacity(func.insts.len() * 8 + 64);
    let (sp_local, pc_local, _) = emit_locals_decl(func, &mut code);
    emit_prologue(func.local_stack_bytes, sp_local, &mut code);

    let ctx = EmitCtx {
        target, str_offsets, func_idx_map, sp_local,
        wasi_fd_write: import_indices.0, wasi_proc_exit: import_indices.1,
        web_imports: import_indices.2,
    };

    if func.label_count == 0 {
        emit_linear_blocks(&func.insts, sp_local, has_ret, &ctx, &mut code);
    } else {
        emit_cfg_loop(func, sp_local, pc_local, has_ret, &ctx, &mut code);
    }
    emit_epilogue(sp_local, has_ret, &mut code);

    write_u32_leb128(code.len() as u32, out);
    out.extend_from_slice(&code);
}

fn emit_locals_decl(func: &IrFunc, code: &mut Vec<u8>) -> (u32, u32, u32) {
    let extra_vregs = func.vreg_count.saturating_sub(func.param_count);
    let mut entries = 0u32;
    if extra_vregs > 0 { entries += 1; }
    entries += 1;
    write_u32_leb128(entries, code);
    if extra_vregs > 0 {
        write_u32_leb128(extra_vregs, code);
        code.push(super::sections::VAL_I64);
    }
    write_u32_leb128(3, code);
    code.push(VAL_I32);

    let sp_local = func.vreg_count;
    let pc_local = func.vreg_count + 1;
    let scratch_i32 = func.vreg_count + 2;
    (sp_local, pc_local, scratch_i32)
}

fn emit_prologue(stack_bytes: u32, sp_local: u32, code: &mut Vec<u8>) {
    code.push(0x23); code.push(0x00);
    code.push(0x21); write_u32_leb128(sp_local, code);
    if stack_bytes > 0 {
        let aligned = (stack_bytes + 15) & !15;
        code.push(0x20); write_u32_leb128(sp_local, code);
        code.push(0x41); write_i32_leb128(aligned as i32, code);
        code.push(0x6A); code.push(0x24); code.push(0x00);
    }
}

fn emit_epilogue(sp_local: u32, has_ret: bool, code: &mut Vec<u8>) {
    code.push(0x20); write_u32_leb128(sp_local, code);
    code.push(0x24); code.push(0x00);
    if has_ret { code.push(0x42); write_i64_leb128(0, code); }
    code.push(0x0B);
}

fn emit_linear_blocks(insts: &[Inst], sp_local: u32, has_ret: bool, ctx: &EmitCtx, code: &mut Vec<u8>) {
    for inst in insts {
        match inst {
            Inst::Ret { val } => emit_ret_terminator(*val, sp_local, has_ret, code),
            Inst::RetPair { v0, v1 } => emit_ret_pair_terminator(*v0, *v1, sp_local, code),
            _ => emit_inst(inst, ctx, code),
        }
    }
}

fn emit_cfg_loop(func: &IrFunc, sp_local: u32, pc_local: u32, has_ret: bool, ctx: &EmitCtx, code: &mut Vec<u8>) {
    code.push(0x41); write_i32_leb128(0, code);
    code.push(0x21); write_u32_leb128(pc_local, code);
    code.push(0x03); code.push(0x40);

    let blocks = partition_blocks(&func.insts, func.label_count);
    for (lbl_idx, b_insts) in blocks.iter().enumerate() {
        code.push(0x20); write_u32_leb128(pc_local, code);
        code.push(0x41); write_i32_leb128(lbl_idx as i32, code);
        code.push(0x46); code.push(0x04); code.push(0x40);
        emit_basic_block(b_insts, lbl_idx as u32, sp_local, pc_local, has_ret, ctx, code);
        code.push(0x0B);
    }
    code.push(0x0B);
}

fn partition_blocks(insts: &[Inst], label_count: u32) -> Vec<Vec<Inst>> {
    let mut blocks: Vec<Vec<Inst>> = vec![Vec::new(); (label_count + 1) as usize];
    let mut cur = 0usize;
    for inst in insts {
        if let Inst::Label(l) = inst {
            cur = (l.0 as usize + 1).min(blocks.len() - 1);
        } else {
            blocks[cur].push(inst.clone());
        }
    }
    blocks
}

fn emit_branch_terminator(cond: u32, then_lbl: u32, else_lbl: u32, pc_local: u32, code: &mut Vec<u8>) {
    code.push(0x20); write_u32_leb128(cond, code);
    code.push(0x50); code.push(0x04); code.push(0x40);
    code.push(0x41); write_i32_leb128((else_lbl + 1) as i32, code);
    code.push(0x21); write_u32_leb128(pc_local, code);
    code.push(0x05);
    code.push(0x41); write_i32_leb128((then_lbl + 1) as i32, code);
    code.push(0x21); write_u32_leb128(pc_local, code);
    code.push(0x0B);
    code.push(0x0C); write_u32_leb128(1, code);
}

fn emit_ret_terminator(val: Option<VReg>, sp_local: u32, has_ret: bool, code: &mut Vec<u8>) {
    code.push(0x20); write_u32_leb128(sp_local, code);
    code.push(0x24); code.push(0x00);
    if let Some(v) = val { code.push(0x20); write_u32_leb128(v.0, code); }
    else if has_ret { code.push(0x42); write_i64_leb128(0, code); }
    code.push(0x0F);
}

fn emit_ret_pair_terminator(v0: VReg, v1: VReg, sp_local: u32, code: &mut Vec<u8>) {
    code.push(0x20); write_u32_leb128(sp_local, code);
    code.push(0x24); code.push(0x00);
    code.push(0x20); write_u32_leb128(v1.0, code);
    code.push(0x24); code.push(0x02);
    code.push(0x20); write_u32_leb128(v0.0, code);
    code.push(0x0F);
}

fn emit_basic_block(
    insts: &[Inst], lbl: u32, sp_local: u32, pc_local: u32, has_ret: bool, ctx: &EmitCtx, code: &mut Vec<u8>,
) {
    let mut has_terminator = false;
    for inst in insts {
        match inst {
            Inst::Jump(target) => {
                code.push(0x41); write_i32_leb128((target.0 + 1) as i32, code);
                code.push(0x21); write_u32_leb128(pc_local, code);
                code.push(0x0C); write_u32_leb128(1, code);
                has_terminator = true;
                break;
            }
            Inst::Branch { cond, then_lbl, else_lbl } => {
                emit_branch_terminator(cond.0, then_lbl.0, else_lbl.0, pc_local, code);
                has_terminator = true;
                break;
            }
            Inst::Ret { val } => {
                emit_ret_terminator(*val, sp_local, has_ret, code);
                has_terminator = true;
                break;
            }
            Inst::RetPair { v0, v1 } => {
                emit_ret_pair_terminator(*v0, *v1, sp_local, code);
                has_terminator = true;
                break;
            }
            other => emit_inst(other, ctx, code),
        }
    }
    if !has_terminator {
        code.push(0x41); write_i32_leb128((lbl + 1) as i32, code);
        code.push(0x21); write_u32_leb128(pc_local, code);
        code.push(0x0C); write_u32_leb128(1, code);
    }
}
