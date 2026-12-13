// SPDX-License-Identifier: Apache-2.0

use std::collections::{BTreeSet, HashMap};
use super::words::SpirvBuilder;
use crate::ir::{Inst, IrModule};

pub struct SpirvBaseTypes {
    pub void_ty: u32,
    pub bool_ty: u32,
    pub u32_ty: u32,
    pub i32_ty: u32,
    pub i64_ty: u32,
    pub f32_ty: u32,
    pub gid_var: u32,
    pub ptr_input_u32: u32,
    pub ptr_ssbo_u32_e: u32,
    pub ptr_ssbo_i32_e: u32,
    pub ptr_pc_u32: u32,
    pub var_w: u32,
    pub var_x: u32,
    pub var_out: u32,
    pub var_pc: u32,
    pub void_fn_ty: u32,
    pub const_u32: HashMap<u32, u32>,
    pub const_i32: HashMap<i32, u32>,
    pub const_i64: HashMap<i64, u32>,
}

fn collect_i64_consts(ir: &IrModule) -> BTreeSet<i64> {
    let mut set = BTreeSet::new();
    set.insert(0);
    for f in &ir.funcs {
        for inst in &f.insts {
            if let Inst::ConstInt { val, .. } = inst {
                set.insert(*val);
            }
        }
    }
    set
}

fn emit_decorations(b: &mut SpirvBuilder, ids: &[u32; 10]) {
    let [gid, rta_u, rta_i, ssbo_u, ssbo_i, pc_s, vw, vx, vo, _vp] = *ids;
    b.emit(71, &[gid, 11, 28]); // BuiltIn GlobalInvocationId
    b.emit(71, &[rta_u, 6, 4]); // ArrayStride 4
    b.emit(71, &[rta_i, 6, 4]);
    b.emit(71, &[ssbo_u, 2]);   // Block
    b.emit(72, &[ssbo_u, 0, 35, 0]);
    b.emit(71, &[ssbo_i, 2]);
    b.emit(72, &[ssbo_i, 0, 35, 0]);
    b.emit(71, &[pc_s, 2]);     // Block (PushConstant { rows, cols })
    b.emit(72, &[pc_s, 0, 35, 0]);
    b.emit(72, &[pc_s, 1, 35, 4]);
    for (idx, var) in [vw, vx, vo].into_iter().enumerate() {
        b.emit(71, &[var, 34, 0]);           // DescriptorSet 0
        b.emit(71, &[var, 33, idx as u32]);  // Binding 0..2
    }
}

pub fn emit_spirv_preamble(b: &mut SpirvBuilder, fn_ids: &[u32], ir: &IrModule) -> SpirvBaseTypes {
    b.emit(17, &[1]);    // OpCapability Shader
    b.emit(17, &[11]);   // OpCapability Int64
    b.emit(14, &[0, 1]); // OpMemoryModel Logical GLSL450
    let (gid_var, var_w, var_x, var_out, var_pc) =
        (b.alloc_id(), b.alloc_id(), b.alloc_id(), b.alloc_id(), b.alloc_id());
    for (i, f) in ir.funcs.iter().enumerate() {
        emit_entry_point(b, fn_ids[i], &f.name, &[gid_var, var_w, var_x, var_out, var_pc]);
    }
    for &fid in fn_ids {
        b.emit(16, &[fid, 17, 64, 1, 1]); // OpExecutionMode LocalSize 64 1 1
    }
    let (rta_u, rta_i, ssbo_u, ssbo_i, pc_s) =
        (b.alloc_id(), b.alloc_id(), b.alloc_id(), b.alloc_id(), b.alloc_id());
    emit_decorations(b, &[gid_var, rta_u, rta_i, ssbo_u, ssbo_i, pc_s, var_w, var_x, var_out, var_pc]);
    emit_types_and_consts(b, ir, [gid_var, rta_u, rta_i, ssbo_u, ssbo_i, pc_s, var_w, var_x, var_out, var_pc])
}

fn emit_scalar_ptr_types(b: &mut SpirvBuilder, u32_ty: u32, i32_ty: u32, ssbo_u: u32, ssbo_i: u32, pc_s: u32) -> [u32; 6] {
    let p = [b.alloc_id(), b.alloc_id(), b.alloc_id(), b.alloc_id(), b.alloc_id(), b.alloc_id()];
    b.emit(32, &[p[0], 12, ssbo_u]);
    b.emit(32, &[p[1], 12, u32_ty]);
    b.emit(32, &[p[2], 12, ssbo_i]);
    b.emit(32, &[p[3], 12, i32_ty]);
    b.emit(32, &[p[4], 9, pc_s]);
    b.emit(32, &[p[5], 9, u32_ty]);
    p
}

fn emit_types_and_consts(b: &mut SpirvBuilder, ir: &IrModule, ids: [u32; 10]) -> SpirvBaseTypes {
    let [gid_var, rta_u, rta_i, ssbo_u, ssbo_i, pc_s, var_w, var_x, var_out, var_pc] = ids;
    let (void_ty, bool_ty, u32_ty, i32_ty, i64_ty, f32_ty) =
        (b.alloc_id(), b.alloc_id(), b.alloc_id(), b.alloc_id(), b.alloc_id(), b.alloc_id());
    b.emit(19, &[void_ty]); b.emit(20, &[bool_ty]);
    b.emit(21, &[u32_ty, 32, 0]); b.emit(21, &[i32_ty, 32, 1]);
    b.emit(21, &[i64_ty, 64, 1]); b.emit(22, &[f32_ty, 32]);
    let v3u32 = b.alloc_id();
    b.emit(23, &[v3u32, u32_ty, 3]);
    let (ptr_in_v3, ptr_input_u32) = (b.alloc_id(), b.alloc_id());
    b.emit(32, &[ptr_in_v3, 1, v3u32]); b.emit(32, &[ptr_input_u32, 1, u32_ty]);
    b.emit(29, &[rta_u, u32_ty]); b.emit(29, &[rta_i, i32_ty]);
    b.emit(30, &[ssbo_u, rta_u]); b.emit(30, &[ssbo_i, rta_i]); b.emit(30, &[pc_s, u32_ty, u32_ty]);
    let [ptr_ssbo_u_s, ptr_ssbo_u32_e, ptr_ssbo_i_s, ptr_ssbo_i32_e, ptr_pc_s, ptr_pc_u32] =
        emit_scalar_ptr_types(b, u32_ty, i32_ty, ssbo_u, ssbo_i, pc_s);
    let void_fn_ty = b.alloc_id();
    b.emit(33, &[void_fn_ty, void_ty]);
    let (const_u32, const_i32, const_i64) = emit_global_consts(b, u32_ty, i32_ty, i64_ty, ir);
    b.emit(59, &[ptr_in_v3, gid_var, 1]);
    b.emit(59, &[ptr_ssbo_u_s, var_w, 12]);
    b.emit(59, &[ptr_ssbo_i_s, var_x, 12]);
    b.emit(59, &[ptr_ssbo_i_s, var_out, 12]);
    b.emit(59, &[ptr_pc_s, var_pc, 9]);
    SpirvBaseTypes {
        void_ty, bool_ty, u32_ty, i32_ty, i64_ty, f32_ty, gid_var, ptr_input_u32,
        ptr_ssbo_u32_e, ptr_ssbo_i32_e, ptr_pc_u32, var_w, var_x, var_out, var_pc,
        void_fn_ty, const_u32, const_i32, const_i64,
    }
}

fn emit_global_consts(
    b: &mut SpirvBuilder,
    u32_ty: u32,
    i32_ty: u32,
    i64_ty: u32,
    ir: &IrModule,
) -> (HashMap<u32, u32>, HashMap<i32, u32>, HashMap<i64, u32>) {
    let mut const_u32 = HashMap::new();
    for v in [0u32, 1, 2, 3, 4, 16, 64] {
        let id = b.alloc_id();
        b.emit(43, &[u32_ty, id, v]);
        const_u32.insert(v, id);
    }
    let mut const_i32 = HashMap::new();
    for v in [-1i32, 0, 1] {
        let id = b.alloc_id();
        b.emit(43, &[i32_ty, id, v as u32]);
        const_i32.insert(v, id);
    }
    let mut const_i64 = HashMap::new();
    for v in collect_i64_consts(ir) {
        let id = b.alloc_id();
        b.emit(43, &[i64_ty, id, v as u32, (v >> 32) as u32]);
        const_i64.insert(v, id);
    }
    (const_u32, const_i32, const_i64)
}

pub fn emit_entry_point(b: &mut SpirvBuilder, fn_id: u32, name: &str, interfaces: &[u32]) {
    let mut words = vec![5u32, fn_id];
    let bytes = name.as_bytes();
    let mut idx = 0;
    while idx < bytes.len() {
        let mut w = 0u32;
        for byte_idx in 0..4 {
            if idx + byte_idx < bytes.len() { w |= (bytes[idx + byte_idx] as u32) << (byte_idx * 8); }
        }
        words.push(w);
        idx += 4;
    }
    if bytes.len().is_multiple_of(4) { words.push(0); }
    words.extend_from_slice(interfaces);
    b.emit(15, &words);
}
