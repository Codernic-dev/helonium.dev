// SPDX-License-Identifier: Apache-2.0

use std::collections::{HashMap, HashSet};

use super::blob::PendingLbl;
use super::encoding::emit_jmp_placeholder;
use super::regalloc_x64::{emit_load_vreg_x64, lookup_vloc};
use crate::ir::opt::cfg::{inst_defs, push_uses};
use crate::ir::opt::regalloc::VLoc;
use crate::ir::{Inst, IrBinOp, IrFunc, LabelId, VReg};

pub struct X64FnOpt {
    pub elided_consts: HashMap<VReg, i64>,
    pub skip_vregs: Vec<bool>,
    pub fused_cmps: HashSet<usize>,
    pub has_calls: bool,
}

fn inlineable_use(idx: usize, inst: &Inst, c: VReg, val: i64, fused: &HashSet<usize>, sc: &HashMap<VReg, i64>) -> bool {
    let fits = i32::try_from(val).is_ok();
    let Inst::BinOp { op, lhs, rhs, .. } = inst else { return false; };
    if *lhs == *rhs || (sc.contains_key(lhs) && sc.contains_key(rhs)) { return false; }
    match op {
        IrBinOp::Add | IrBinOp::Mul => fits && (*rhs == c || *lhs == c),
        IrBinOp::Sub => fits && *rhs == c,
        IrBinOp::Eq | IrBinOp::Ne | IrBinOp::Lt | IrBinOp::Le | IrBinOp::Gt | IrBinOp::Ge => {
            fused.contains(&idx) && fits && (*rhs == c || *lhs == c)
        }
        IrBinOp::Div | IrBinOp::Rem => val > 0 && *rhs == c,
        IrBinOp::BitAnd | IrBinOp::BitOr | IrBinOp::BitXor | IrBinOp::Shl | IrBinOp::Shr => false,
    }
}

fn collect_counts(f: &IrFunc) -> (Vec<u32>, Vec<u32>, HashMap<VReg, i64>, bool) {
    let mut def_counts = vec![0u32; f.vreg_count as usize];
    let mut use_counts = vec![0u32; f.vreg_count as usize];
    let mut const_vals = HashMap::new();
    let mut uses = Vec::new();
    let mut has_calls = false;
    for ins in &f.insts {
        if matches!(ins, Inst::Call { .. } | Inst::CallPair { .. } | Inst::CallIndirect { .. } | Inst::RtCall { .. }
            | Inst::Spawn { .. } | Inst::PrintInt { .. } | Inst::PrintBool { .. } | Inst::PrintStr { .. }) {
            has_calls = true;
        }
        for d in inst_defs(ins).into_iter().flatten() {
            if let Some(c) = def_counts.get_mut(d.0 as usize) { *c += 1; }
        }
        uses.clear();
        push_uses(ins, &mut uses);
        for u in &uses { if let Some(c) = use_counts.get_mut(u.0 as usize) { *c += 1; } }
    }
    for ins in &f.insts {
        if let Inst::ConstInt { dst, val } = *ins {
            if def_counts.get(dst.0 as usize) == Some(&1) { const_vals.insert(dst, val); }
        }
    }
    (def_counts, use_counts, const_vals, has_calls)
}

pub fn analyze_fn_x64(f: &IrFunc) -> X64FnOpt {
    let (_, use_counts, const_vals, has_calls) = collect_counts(f);
    let mut uses = Vec::new();
    let mut skip_vregs = vec![false; f.vreg_count as usize];
    let mut fused_cmps = HashSet::new();
    for i in 0..f.insts.len().saturating_sub(1) {
        if let (Inst::BinOp { op, dst, .. }, Inst::Branch { cond, .. }) = (&f.insts[i], &f.insts[i + 1]) {
            if is_cmp_op(*op) && dst == cond && use_counts.get(dst.0 as usize) == Some(&1) {
                fused_cmps.insert(i);
                skip_vregs[dst.0 as usize] = true;
            }
        }
    }
    let mut elided_consts = HashMap::new();
    for (&v, &val) in &const_vals {
        let ok = f.insts.iter().enumerate().all(|(idx, ins)| {
            uses.clear();
            push_uses(ins, &mut uses);
            !uses.contains(&v) || inlineable_use(idx, ins, v, val, &fused_cmps, &const_vals)
        });
        if ok { elided_consts.insert(v, val); skip_vregs[v.0 as usize] = true; }
    }
    X64FnOpt { elided_consts, skip_vregs, fused_cmps, has_calls }
}

pub fn is_cmp_op(op: IrBinOp) -> bool {
    matches!(op, IrBinOp::Eq | IrBinOp::Ne | IrBinOp::Lt | IrBinOp::Le | IrBinOp::Gt | IrBinOp::Ge)
}

fn flip_cmp(op: IrBinOp) -> IrBinOp {
    match op {
        IrBinOp::Lt => IrBinOp::Gt, IrBinOp::Le => IrBinOp::Ge,
        IrBinOp::Gt => IrBinOp::Lt, IrBinOp::Ge => IrBinOp::Le,
        other => other,
    }
}

pub fn emit_mov_imm_x64(code: &mut Vec<u8>, hw: u8, val: i64) {
    if val == 0 {
        if hw >= 8 { code.push(0x45); }
        code.extend_from_slice(&[0x31, 0xc0 | ((hw & 7) << 3) | (hw & 7)]);
    } else if (0..=u32::MAX as i64).contains(&val) {
        if hw >= 8 { code.push(0x41); }
        code.push(0xb8 + (hw & 7));
        code.extend_from_slice(&(val as u32).to_le_bytes());
    } else if let Ok(v32) = i32::try_from(val) {
        let rex = 0x48 | u8::from(hw >= 8);
        code.extend_from_slice(&[rex, 0xc7, 0xc0 | (hw & 7)]);
        code.extend_from_slice(&v32.to_le_bytes());
    } else {
        let rex = 0x48 | u8::from(hw >= 8);
        code.extend_from_slice(&[rex, 0xb8 + (hw & 7)]);
        code.extend_from_slice(&val.to_le_bytes());
    }
}

pub fn emit_alu_reg_reg(code: &mut Vec<u8>, opcode: u8, rm_dst: u8, reg_rhs: u8) {
    let rex = 0x48 | if reg_rhs >= 8 { 4 } else { 0 } | u8::from(rm_dst >= 8);
    let modrm = 0xc0 | ((reg_rhs & 7) << 3) | (rm_dst & 7);
    code.extend_from_slice(&[rex, opcode, modrm]);
}

pub fn emit_alu_reg_imm32(code: &mut Vec<u8>, ext: u8, dst: u8, imm: i32) {
    let rex = 0x48 | u8::from(dst >= 8);
    let modrm = 0xc0 | (ext << 3) | (dst & 7);
    if let Ok(b) = i8::try_from(imm) {
        code.extend_from_slice(&[rex, 0x83, modrm, b as u8]);
    } else {
        code.extend_from_slice(&[rex, 0x81, modrm]);
        code.extend_from_slice(&imm.to_le_bytes());
    }
}

pub fn emit_lea_disp32(code: &mut Vec<u8>, dst: u8, base: u8, disp: i32) {
    let rex = 0x48 | if dst >= 8 { 4 } else { 0 } | u8::from(base >= 8);
    if let Ok(b) = i8::try_from(disp) {
        code.extend_from_slice(&[rex, 0x8d, 0x40 | ((dst & 7) << 3) | (base & 7)]);
        if (base & 7) == 4 { code.push(0x24); }
        code.push(b as u8);
    } else {
        code.extend_from_slice(&[rex, 0x8d, 0x80 | ((dst & 7) << 3) | (base & 7)]);
        if (base & 7) == 4 { code.push(0x24); }
        code.extend_from_slice(&disp.to_le_bytes());
    }
}

pub fn emit_imul_reg_imm32(code: &mut Vec<u8>, dst: u8, src: u8, imm: i32) {
    let rex = 0x48 | if dst >= 8 { 4 } else { 0 } | u8::from(src >= 8);
    let modrm = 0xc0 | ((dst & 7) << 3) | (src & 7);
    if let Ok(b) = i8::try_from(imm) {
        code.extend_from_slice(&[rex, 0x6b, modrm, b as u8]);
    } else {
        code.extend_from_slice(&[rex, 0x69, modrm]);
        code.extend_from_slice(&imm.to_le_bytes());
    }
}

pub fn resolve_reg_or_load(code: &mut Vec<u8>, stack: u32, v: VReg, scratch: u8) -> u8 {
    match lookup_vloc(v) {
        Some(VLoc::Reg(hw)) => hw,
        _ => { emit_load_vreg_x64(code, stack, scratch, v); scratch }
    }
}

pub fn emit_fused_cmp_branch(
    code: &mut Vec<u8>,
    stack: u32,
    opt: &X64FnOpt,
    cmp: (IrBinOp, VReg, VReg),
    labels: (LabelId, LabelId, bool),
    pending: &mut Vec<PendingLbl>,
) {
    let (mut op, mut lhs, mut rhs) = cmp;
    let (then_lbl, else_lbl, elide_else) = labels;
    if opt.elided_consts.contains_key(&lhs) && !opt.elided_consts.contains_key(&rhs) {
        std::mem::swap(&mut lhs, &mut rhs);
        op = flip_cmp(op);
    }
    let lh = resolve_reg_or_load(code, stack, lhs, 0);
    if let Some(&imm) = opt.elided_consts.get(&rhs) {
        emit_alu_reg_imm32(code, 7, lh, imm as i32);
    } else {
        let rh = resolve_reg_or_load(code, stack, rhs, 1);
        emit_alu_reg_reg(code, 0x39, lh, rh);
    }
    let jcc_op = match op {
        IrBinOp::Eq => 0x84, IrBinOp::Ne => 0x85, IrBinOp::Lt => 0x8c,
        IrBinOp::Le => 0x8e, IrBinOp::Gt => 0x8f, IrBinOp::Ge => 0x8d, _ => 0x84,
    };
    code.extend_from_slice(&[0x0f, jcc_op]);
    let d_then = code.len();
    code.extend_from_slice(&[0, 0, 0, 0]);
    pending.push(PendingLbl { disp_pos: d_then, label_id: then_lbl.0 });
    if !elide_else {
        let d_else = emit_jmp_placeholder(code);
        pending.push(PendingLbl { disp_pos: d_else, label_id: else_lbl.0 });
    }
}