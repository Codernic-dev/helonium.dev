// SPDX-License-Identifier: Apache-2.0

use std::fmt::Write;

pub mod c_bindgen;
pub mod c_bindgen_emit;
pub mod sdk_bindings;
pub mod sdk_types;
pub mod symbols;
pub mod wit_bindings;

pub use c_bindgen::{generate_c_bindings, parse_c_header_to_hl};
pub use sdk_bindings::emit_sdk_bindings;
pub use symbols::*;
pub use wit_bindings::{emit_wit_from_ast, generate_wit};

pub fn hex_encode(bytes: &[u8; 32]) -> String {
    let mut s = String::with_capacity(64);
    for b in bytes { let _ = write!(s, "{:02x}", b); }
    s
}
