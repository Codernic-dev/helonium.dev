// SPDX-License-Identifier: Apache-2.0

pub mod blob;
pub mod encoding;
pub mod fn_prologue;
pub mod helpers;
pub mod inst_alu;
pub mod inst_closure;
pub mod inst_compact;
pub mod inst_control;
pub mod inst_fp;
pub mod inst_mem;
pub mod inst_simd;
pub mod inst_simd_ternary;
pub mod inst_simd_ternary_4r;
pub mod loop_accum_arm64;
pub mod loop_simd_arm64;
pub mod loop_simd_dot_arm64;
pub mod loop_simd_expr_arm64;
pub mod loop_simd_f32_arm64;
pub mod loop_simd_fp_arm64;
pub mod loop_simd_fp_dot_arm64;
pub mod loop_simd_map_arm64;
pub mod loop_simd_minmax_arm64;
pub mod loop_simd_select_arm64;
pub mod loop_simd_shift_arm64;
pub mod loop_simd_unary_fma_arm64;
pub mod loop_simd_xor_arm64;
pub mod loop_unroll_arm64;
pub mod module;
pub mod registers;

pub use module::{compile_hosted_module, compile_module, compile_module_with_debug, OsAbi};
