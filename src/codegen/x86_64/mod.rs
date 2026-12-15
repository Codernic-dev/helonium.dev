// SPDX-License-Identifier: Apache-2.0

pub mod blob;
pub mod encoding;
pub mod fast_div_x64;
pub mod fast_emit;
pub mod fn_prologue;
pub mod helpers;
pub mod inst_alu;
pub mod inst_compact;
pub mod inst_control;
pub mod inst_fp;
pub mod inst_mem;
pub mod inst_simd;
pub mod inst_simd_ternary;
pub mod inst_simd_ternary_4r;
pub mod loop_accum_x64;
pub mod loop_simd_dot_x64;
pub mod loop_simd_expr_x64;
pub mod loop_simd_f32_x64;
pub mod loop_simd_fp_dot_x64;
pub mod loop_simd_fp_x64;
pub mod loop_simd_map_x64;
pub mod loop_simd_minmax_x64;
pub mod loop_simd_select_x64;
pub mod loop_simd_shift_x64;
pub mod loop_simd_unary_fma_x64;
pub mod loop_simd_x64;
pub mod loop_simd_xor_x64;
pub mod loop_unroll_x64;
pub mod module;
pub mod regalloc_x64;
pub mod registers;

pub use module::{compile_hosted_module, compile_module, compile_module_with_debug, OsAbi};
