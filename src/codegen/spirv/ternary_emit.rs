// SPDX-License-Identifier: Apache-2.0

use super::types_decls::SpirvBaseTypes;
use super::words::SpirvBuilder;

pub fn emit_spirv_ternary_fn(b: &mut SpirvBuilder, t: &SpirvBaseTypes, fn_id: u32) {
    let (c0, c1, c2, c3) = (t.const_u32[&0], t.const_u32[&1], t.const_u32[&2], t.const_u32[&3]);
    b.emit(54, &[t.void_ty, fn_id, 0, t.void_fn_ty]); // OpFunction
    let (entry_l, active_l, exit_l, hdr_l, body_l, cont_l, merge_l) = (
        b.alloc_id(), b.alloc_id(), b.alloc_id(), b.alloc_id(), b.alloc_id(), b.alloc_id(), b.alloc_id(),
    );
    b.emit(248, &[entry_l]);
    let (gid_ptr, row, p_rows, p_cols, rows, cols, row_ok) = (
        b.alloc_id(), b.alloc_id(), b.alloc_id(), b.alloc_id(), b.alloc_id(), b.alloc_id(), b.alloc_id(),
    );
    b.emit(65, &[t.ptr_input_u32, gid_ptr, t.gid_var, c0]);
    b.emit(61, &[t.u32_ty, row, gid_ptr]);
    b.emit(65, &[t.ptr_pc_u32, p_rows, t.var_pc, c0]);
    b.emit(61, &[t.u32_ty, rows, p_rows]);
    b.emit(65, &[t.ptr_pc_u32, p_cols, t.var_pc, c1]);
    b.emit(61, &[t.u32_ty, cols, p_cols]);
    b.emit(176, &[t.bool_ty, row_ok, row, rows]);
    b.emit(247, &[exit_l, 0]);
    b.emit(250, &[row_ok, active_l, exit_l]);

    b.emit(248, &[active_l]);
    let (cols_p3, stride, row_byte_base) = (b.alloc_id(), b.alloc_id(), b.alloc_id());
    b.emit(128, &[t.u32_ty, cols_p3, cols, c3]);
    b.emit(196, &[t.u32_ty, stride, cols_p3, c2]);
    b.emit(132, &[t.u32_ty, row_byte_base, row, stride]);
    b.emit(249, &[hdr_l]);

    emit_ternary_loop(b, t, [active_l, hdr_l, body_l, cont_l, merge_l, exit_l], [row, cols, row_byte_base]);
}

fn emit_ternary_loop(b: &mut SpirvBuilder, t: &SpirvBaseTypes, lbls: [u32; 6], dims: [u32; 3]) {
    let [active_l, hdr_l, body_l, cont_l, merge_l, exit_l] = lbls;
    let [row, cols, row_byte_base] = dims;
    let (c0, c1, c2, c3) = (t.const_u32[&0], t.const_u32[&1], t.const_u32[&2], t.const_u32[&3]);
    let (ci0, ci1, cim1) = (t.const_i32[&0], t.const_i32[&1], t.const_i32[&-1]);

    b.emit(248, &[hdr_l]);
    let (col_idx, acc, next_col, next_acc, cond) = (b.alloc_id(), b.alloc_id(), b.alloc_id(), b.alloc_id(), b.alloc_id());
    b.emit(245, &[t.u32_ty, col_idx, c0, active_l, next_col, cont_l]);
    b.emit(245, &[t.i32_ty, acc, ci0, active_l, next_acc, cont_l]);
    b.emit(176, &[t.bool_ty, cond, col_idx, cols]);
    b.emit(247, &[merge_l, cont_l, 0]);
    b.emit(250, &[cond, body_l, merge_l]);

    emit_ternary_body(b, t, [hdr_l, body_l, cont_l, row_byte_base, col_idx, acc, next_col, next_acc], [c0, c1, c2, c3, ci0, ci1, cim1]);

    b.emit(248, &[merge_l]);
    let out_ptr = b.alloc_id();
    b.emit(65, &[t.ptr_ssbo_i32_e, out_ptr, t.var_out, c0, row]);
    b.emit(62, &[out_ptr, acc]);
    b.emit(249, &[exit_l]);

    b.emit(248, &[exit_l]);
    b.emit(253, &[]);
    b.emit(56, &[]);
}

fn emit_ternary_body(b: &mut SpirvBuilder, t: &SpirvBaseTypes, ids: [u32; 8], cs: [u32; 7]) {
    let [hdr_l, body_l, cont_l, row_byte_base, col_idx, acc, next_col, next_acc] = ids;
    let [c0, c1, c2, c3, ci0, ci1, cim1] = cs;
    b.emit(248, &[body_l]);
    let (b_off, byte_idx, w_idx, b_mod4, b_shl, sub_mod4, sub_shl, tot_shl) = (
        b.alloc_id(), b.alloc_id(), b.alloc_id(), b.alloc_id(), b.alloc_id(), b.alloc_id(), b.alloc_id(), b.alloc_id(),
    );
    b.emit(196, &[t.u32_ty, b_off, col_idx, c2]);
    b.emit(128, &[t.u32_ty, byte_idx, row_byte_base, b_off]);
    b.emit(196, &[t.u32_ty, w_idx, byte_idx, c2]);
    b.emit(199, &[t.u32_ty, b_mod4, byte_idx, c3]);
    b.emit(198, &[t.u32_ty, b_shl, b_mod4, c3]);
    b.emit(199, &[t.u32_ty, sub_mod4, col_idx, c3]);
    b.emit(198, &[t.u32_ty, sub_shl, sub_mod4, c1]);
    b.emit(197, &[t.u32_ty, tot_shl, b_shl, sub_shl]);

    let (w_ptr, w_word, shifted, code, x_ptr, x_val) = (b.alloc_id(), b.alloc_id(), b.alloc_id(), b.alloc_id(), b.alloc_id(), b.alloc_id());
    b.emit(65, &[t.ptr_ssbo_u32_e, w_ptr, t.var_w, c0, w_idx]);
    b.emit(61, &[t.u32_ty, w_word, w_ptr]);
    b.emit(196, &[t.u32_ty, shifted, w_word, tot_shl]);
    b.emit(199, &[t.u32_ty, code, shifted, c3]);
    b.emit(65, &[t.ptr_ssbo_i32_e, x_ptr, t.var_x, c0, col_idx]);
    b.emit(61, &[t.i32_ty, x_val, x_ptr]);

    let (is_pos, is_neg, sel_n, w_sign, prod) = (b.alloc_id(), b.alloc_id(), b.alloc_id(), b.alloc_id(), b.alloc_id());
    b.emit(170, &[t.bool_ty, is_pos, code, c1]);
    b.emit(170, &[t.bool_ty, is_neg, code, c2]);
    b.emit(169, &[t.i32_ty, sel_n, is_neg, cim1, ci0]);
    b.emit(169, &[t.i32_ty, w_sign, is_pos, ci1, sel_n]);
    b.emit(132, &[t.i32_ty, prod, x_val, w_sign]);
    b.emit(128, &[t.i32_ty, next_acc, acc, prod]);
    b.emit(249, &[cont_l]);

    b.emit(248, &[cont_l]);
    b.emit(128, &[t.u32_ty, next_col, col_idx, c1]);
    b.emit(249, &[hdr_l]);
}
